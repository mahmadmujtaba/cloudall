//! HTTP REST daemon service. Runs standalone (`cloudalld`) or embedded inside
//! the desktop GUI process; clients talk to it over localhost HTTP.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use cloudall_core::{ConflictPolicy, ProviderKind, SyncMode};
use cloudall_providers::error::ErrorClass;
use cloudall_providers::gdrive::{
    build_auth_url, exchange_code_with_default_client, generate_pkce, GdriveProvider,
};
use cloudall_providers::mock::MockProvider;
use cloudall_providers::{CloudProvider, ProviderError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, Notify};

use crate::auth::{
    gdrive_options_from_remote, redirect_port, spawn_callback_server, CALLBACK_PATH,
};
use crate::config::{Config, PairConfig, Paths, RemoteConfig};
use crate::db::{now_ms, ControlDb, PairDb};
use crate::engine::{run_cycle, SyncSummary};
use crate::secrets::{SecretGdriveTokenStore, SecretStore, SystemSecretStore};

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
        }
    }

    fn conflict(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

#[derive(Clone, Debug, Default, Deserialize)]
struct PauseState {
    #[serde(skip)]
    all: bool,
    #[serde(skip)]
    pairs: HashSet<String>,
    #[serde(skip)]
    remotes: HashSet<String>,
}

#[derive(Clone, Debug)]
struct EventRecord {
    seq: u64,
    ts: i64,
    method: String,
    params: Value,
}

#[derive(Clone, Debug, Serialize)]
struct AuthFlowState {
    flow_id: String,
    remote_id: String,
    status: String,
    auth_url: String,
    redirect_uri: String,
    error: Option<String>,
    created_at_ms: i64,
}

pub struct DaemonState {
    paths: Paths,
    config: Mutex<Config>,
    db: Mutex<ControlDb>,
    pause: Mutex<PauseState>,
    events: Mutex<VecDeque<EventRecord>>,
    seq: AtomicU64,
    sync_lock: Mutex<()>,
    started_at_ms: i64,
    shutdown: Notify,
    secrets: Arc<SystemSecretStore>,
    auth_flows: Mutex<HashMap<String, AuthFlowState>>,
}

#[derive(Deserialize)]
struct AddRemoteRequest {
    id: Option<String>,
    kind: ProviderKind,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    endpoint: Option<String>,
    #[serde(default)]
    options: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
struct AddPairRequest {
    id: Option<String>,
    remote: String,
    #[serde(default = "default_remote_root")]
    remote_root: String,
    local_root: String,
    #[serde(default)]
    mode: Option<SyncMode>,
    #[serde(default)]
    conflict_policy: Option<ConflictPolicy>,
    #[serde(default)]
    ignore_file: Option<String>,
}

fn default_remote_root() -> String {
    "/".to_owned()
}

#[derive(Deserialize)]
struct SyncNowRequest {
    #[serde(default)]
    pair_id: Option<String>,
}

#[derive(Deserialize)]
struct PauseRequest {
    scope: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    duration_s: Option<u64>,
}

#[derive(Deserialize)]
struct EventsQuery {
    #[serde(default)]
    since: u64,
}

impl DaemonState {
    fn load(paths: Paths) -> io::Result<Arc<Self>> {
        paths.ensure_dirs()?;
        let config = Config::load_or_create(&paths.config_file)?;
        let db = ControlDb::open(&paths.state_db).map_err(io::Error::other)?;
        db.sync_config(&config).map_err(io::Error::other)?;
        let secrets = Arc::new(
            SystemSecretStore::open(&paths.data_dir, paths.use_keyring)
                .map_err(|error| io::Error::other(error.to_string()))?,
        );
        Ok(Arc::new(Self {
            paths,
            config: Mutex::new(config),
            db: Mutex::new(db),
            pause: Mutex::new(PauseState::default()),
            events: Mutex::new(VecDeque::new()),
            seq: AtomicU64::new(0),
            sync_lock: Mutex::new(()),
            started_at_ms: now_ms(),
            shutdown: Notify::new(),
            secrets,
            auth_flows: Mutex::new(HashMap::new()),
        }))
    }

    async fn record_event(&self, method: &str, params: Value) {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let record = EventRecord {
            seq,
            ts: now_ms(),
            method: method.to_owned(),
            params,
        };
        let mut events = self.events.lock().await;
        events.push_back(record);
        while events.len() > 512 {
            events.pop_front();
        }
    }

    fn provider_for(&self, remote: &RemoteConfig) -> Result<Box<dyn CloudProvider>, ProviderError> {
        match remote.kind {
            ProviderKind::Gdrive => {
                let options = gdrive_options_from_remote(remote);
                let store = Arc::new(SecretGdriveTokenStore {
                    secrets: self.secrets.clone(),
                    key: remote.secret_ref.clone(),
                });
                let provider = GdriveProvider::new(options, store)?;
                Ok(Box::new(provider))
            }
            _ => {
                let provider = MockProvider::new(remote.kind, self.paths.remote_root(&remote.id))
                    .map_err(|error| {
                    ProviderError::new(ErrorClass::Local, error.to_string())
                })?;
                Ok(Box::new(provider))
            }
        }
    }

    async fn run_sync(self: &Arc<Self>, pair_filter: Option<String>) -> ApiResult<Value> {
        let _guard = self.sync_lock.lock().await;
        let config = self.config.lock().await.clone();
        let pause = self.pause.lock().await.clone();
        let targets: Vec<PairConfig> = match pair_filter {
            Some(pair_id) => {
                let pair = config
                    .pair(&pair_id)
                    .cloned()
                    .ok_or_else(|| ApiError::not_found(format!("unknown pair: {pair_id}")))?;
                vec![pair]
            }
            None => config.pairs.clone(),
        };

        let cycle_id = format!("cycle-{}", now_ms());
        let mut totals = SyncSummary::default();
        let mut pair_results = Vec::new();

        for pair in targets {
            if !pair.enabled
                || pause.all
                || pause.pairs.contains(&pair.id)
                || pause.remotes.contains(&pair.remote)
            {
                self.db
                    .lock()
                    .await
                    .set_pair_status(&pair.id, "paused", None, None)
                    .map_err(|error| ApiError::internal(error.to_string()))?;
                pair_results.push(json!({
                    "pair_id": pair.id,
                    "state": "paused",
                    "items_synced": 0,
                    "conflicts": 0,
                    "errors": 0
                }));
                continue;
            }
            let Some(remote) = config.remote(&pair.remote).cloned() else {
                let message = format!("pair {} references unknown remote {}", pair.id, pair.remote);
                self.db
                    .lock()
                    .await
                    .set_pair_status(&pair.id, "error", None, Some(&message))
                    .map_err(|error| ApiError::internal(error.to_string()))?;
                totals.errors += 1;
                pair_results.push(json!({
                    "pair_id": pair.id,
                    "state": "error",
                    "error": message
                }));
                continue;
            };

            self.db
                .lock()
                .await
                .set_pair_status(&pair.id, "syncing", None, None)
                .map_err(|error| ApiError::internal(error.to_string()))?;
            self.record_event(
                "status.changed",
                json!({"pair_id": pair.id, "state": "syncing"}),
            )
            .await;

            let provider = match self.provider_for(&remote) {
                Ok(provider) => provider,
                Err(error) => {
                    let message = format!("provider init failed: {error}");
                    let state = if error.class == ErrorClass::AuthRequired {
                        "auth_required"
                    } else {
                        "error"
                    };
                    self.db
                        .lock()
                        .await
                        .set_pair_status(&pair.id, state, None, Some(&message))
                        .map_err(|error| ApiError::internal(error.to_string()))?;
                    if error.class == ErrorClass::AuthRequired {
                        self.record_event(
                            "auth.required",
                            json!({
                                "pair_id": pair.id,
                                "remote_id": remote.id,
                                "kind": remote.kind.as_str()
                            }),
                        )
                        .await;
                    }
                    totals.errors += 1;
                    pair_results.push(json!({
                        "pair_id": pair.id,
                        "state": state,
                        "error": message
                    }));
                    continue;
                }
            };

            let mut events = Vec::new();
            let result = run_cycle(&self.paths, &pair, provider.as_ref(), &mut |event| {
                events.push(event);
            })
            .await;

            for event in events {
                let params = serde_json::to_value(&event).unwrap_or(Value::Null);
                let method = match event.op.as_str() {
                    "conflict_copy"
                    | "conflict_prefer_local"
                    | "conflict_prefer_remote"
                    | "restore_remote"
                    | "reupload_local" => "conflict.detected",
                    "error" => "item.failed",
                    _ => "item.synced",
                };
                self.record_event(method, params).await;
            }

            match result {
                Ok(summary) => {
                    totals.items_synced += summary.items_synced;
                    totals.conflicts += summary.conflicts;
                    totals.errors += summary.errors;
                    self.db
                        .lock()
                        .await
                        .set_pair_status(&pair.id, "idle", Some(now_ms()), None)
                        .map_err(|error| ApiError::internal(error.to_string()))?;
                    self.record_event(
                        "status.changed",
                        json!({
                            "pair_id": pair.id,
                            "state": "idle",
                            "items_synced": summary.items_synced,
                            "conflicts": summary.conflicts,
                            "errors": summary.errors
                        }),
                    )
                    .await;
                    pair_results.push(json!({
                        "pair_id": pair.id,
                        "state": "idle",
                        "items_synced": summary.items_synced,
                        "conflicts": summary.conflicts,
                        "errors": summary.errors
                    }));
                }
                Err(error) => {
                    totals.errors += 1;
                    self.db
                        .lock()
                        .await
                        .set_pair_status(&pair.id, "error", None, Some(&error))
                        .map_err(|error| ApiError::internal(error.to_string()))?;
                    self.record_event(
                        "status.changed",
                        json!({"pair_id": pair.id, "state": "error", "error": error}),
                    )
                    .await;
                    pair_results.push(json!({
                        "pair_id": pair.id,
                        "state": "error",
                        "error": error
                    }));
                }
            }
        }

        Ok(json!({
            "cycle_id": cycle_id,
            "items_synced": totals.items_synced,
            "conflicts": totals.conflicts,
            "errors": totals.errors,
            "pairs": pair_results
        }))
    }
}

async fn health(State(state): State<Arc<DaemonState>>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "cloudalld",
        "version": env!("CARGO_PKG_VERSION"),
        "pid": std::process::id(),
        "started_at_ms": state.started_at_ms,
        "api_version": "v1"
    }))
}

async fn status(State(state): State<Arc<DaemonState>>) -> ApiResult<Json<Value>> {
    let config = state.config.lock().await.clone();
    let statuses = state
        .db
        .lock()
        .await
        .all_statuses()
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let pause = state.pause.lock().await.clone();
    let pairs: Vec<Value> = config
        .pairs
        .iter()
        .map(|pair| {
            let status = statuses.get(&pair.id);
            json!({
                "pair_id": pair.id,
                "remote_id": pair.remote,
                "remote_root": pair.remote_root,
                "local_root": pair.local_root,
                "mode": format_mode(pair.mode),
                "enabled": pair.enabled,
                "state": status.map(|s| s.state.clone()).unwrap_or_else(|| "idle".to_owned()),
                "last_sync_at": status.and_then(|s| s.last_sync_at),
                "error": status.and_then(|s| s.error.clone()),
                "paused": pause.all || pause.pairs.contains(&pair.id) || pause.remotes.contains(&pair.remote)
            })
        })
        .collect();
    let overall = if pause.all {
        "paused"
    } else if pairs.iter().any(|pair| pair["state"] == "auth_required") {
        "auth_required"
    } else if pairs
        .iter()
        .any(|pair| pair["state"] == "syncing" || pair["state"] == "scanning")
    {
        "syncing"
    } else {
        "idle"
    };
    Ok(Json(json!({
        "daemon": {
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "started_at_ms": state.started_at_ms,
            "data_dir": state.paths.data_dir,
        },
        "overall_state": overall,
        "remotes_count": config.remotes.len(),
        "pairs_count": pairs.len(),
        "pairs": pairs,
        "paused_all": pause.all,
        "events_seq": state.seq.load(Ordering::Relaxed),
        "totals": { "active_transfers": 0, "up_bps": 0, "down_bps": 0 }
    })))
}

async fn list_remotes(State(state): State<Arc<DaemonState>>) -> ApiResult<Json<Value>> {
    let config = state.config.lock().await.clone();
    let remotes: Vec<Value> = config
        .remotes
        .iter()
        .map(|remote| {
            let is_gdrive = remote.kind == ProviderKind::Gdrive;
            let connected = if is_gdrive {
                state.secrets.has(&remote.secret_ref)
            } else {
                true
            };
            json!({
                "remote_id": remote.id,
                "kind": remote.kind.as_str(),
                "display_name": remote.display_name,
                "account": remote.account,
                "endpoint": remote.endpoint,
                "connected": connected,
                "mock": !is_gdrive,
            })
        })
        .collect();
    Ok(Json(json!({ "items": remotes })))
}

async fn add_remote(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<AddRemoteRequest>,
) -> ApiResult<Json<Value>> {
    let mut config = state.config.lock().await;
    let id = match body.id {
        Some(id) if !id.trim().is_empty() => {
            if config.remote(id.trim()).is_some() {
                return Err(ApiError::conflict(format!("remote already exists: {id}")));
            }
            id.trim().to_owned()
        }
        _ => {
            let base = format!("{}-{}", body.kind.as_str(), now_ms());
            let mut candidate = base.clone();
            let mut suffix = 1;
            while config.remote(&candidate).is_some() {
                candidate = format!("{base}-{suffix}");
                suffix += 1;
            }
            candidate
        }
    };
    let remote = RemoteConfig {
        secret_ref: format!("cloudall/remotes/{id}"),
        display_name: body
            .display_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| body.kind.as_str().to_owned()),
        id: id.clone(),
        kind: body.kind,
        account: body.account.filter(|value| !value.trim().is_empty()),
        endpoint: body.endpoint.filter(|value| !value.trim().is_empty()),
        options: body
            .options
            .unwrap_or_default()
            .into_iter()
            .map(|(key, value)| (key, toml::Value::String(value)))
            .collect(),
    };
    config.remotes.push(remote.clone());
    config
        .save(&state.paths.config_file)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    state
        .db
        .lock()
        .await
        .upsert_remote(&remote, now_ms())
        .map_err(|error| ApiError::internal(error.to_string()))?;
    drop(config);
    if let Err(error) = fs::create_dir_all(state.paths.remote_root(&remote.id)) {
        return Err(ApiError::internal(format!(
            "failed to create mock remote root: {error}"
        )));
    }
    state
        .record_event("remote.added", json!({ "remote_id": remote.id }))
        .await;
    Ok(Json(json!({
        "remote_id": remote.id,
        "kind": remote.kind.as_str(),
        "display_name": remote.display_name,
        "mock": true
    })))
}

async fn remove_remote(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let mut config = state.config.lock().await;
    if config.pairs.iter().any(|pair| pair.remote == id) {
        return Err(ApiError::conflict(
            "remote is referenced by one or more pairs",
        ));
    }
    if let Some(pos) = config.remotes.iter().position(|remote| remote.id == id) {
        let removed = config.remotes.remove(pos);
        config
            .save(&state.paths.config_file)
            .map_err(|error| ApiError::internal(error.to_string()))?;
        state
            .db
            .lock()
            .await
            .remove_remote_row(&id)
            .map_err(|error| ApiError::internal(error.to_string()))?;
        drop(config);
        let _ = state.secrets.delete(&removed.secret_ref);
        state
            .record_event("remote.removed", json!({ "remote_id": id }))
            .await;
        Ok(Json(json!({ "removed": id })))
    } else {
        Err(ApiError::not_found(format!("unknown remote: {id}")))
    }
}

async fn list_pairs(State(state): State<Arc<DaemonState>>) -> ApiResult<Json<Value>> {
    let config = state.config.lock().await.clone();
    let statuses = state
        .db
        .lock()
        .await
        .all_statuses()
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let items: Vec<Value> = config
        .pairs
        .iter()
        .map(|pair| {
            let status = statuses.get(&pair.id);
            json!({
                "pair_id": pair.id,
                "remote_id": pair.remote,
                "remote_root": pair.remote_root,
                "local_root": pair.local_root,
                "mode": format_mode(pair.mode),
                "conflict_policy": format_conflict(pair.conflict_policy),
                "enabled": pair.enabled,
                "status": status.map(|s| json!({
                    "state": s.state,
                    "last_sync_at": s.last_sync_at,
                    "error": s.error,
                    "updated_at": s.updated_at
                }))
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

async fn add_pair(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<AddPairRequest>,
) -> ApiResult<Json<Value>> {
    let mut config = state.config.lock().await;
    if config.remote(&body.remote).is_none() {
        return Err(ApiError::bad_request(format!(
            "unknown remote: {}",
            body.remote
        )));
    }
    if body.local_root.trim().is_empty() {
        return Err(ApiError::bad_request("local_root is required"));
    }
    let local_path = std::path::PathBuf::from(&body.local_root);
    fs::create_dir_all(&local_path).map_err(|error| {
        ApiError::bad_request(format!(
            "cannot create local_root {}: {error}",
            body.local_root
        ))
    })?;
    let id = match body.id {
        Some(id) if !id.trim().is_empty() => {
            if config.pair(id.trim()).is_some() {
                return Err(ApiError::conflict(format!("pair already exists: {id}")));
            }
            id.trim().to_owned()
        }
        _ => {
            let base = format!("{}-{}", body.remote, now_ms());
            let mut candidate = base.clone();
            let mut suffix = 1;
            while config.pair(&candidate).is_some() {
                candidate = format!("{base}-{suffix}");
                suffix += 1;
            }
            candidate
        }
    };
    let pair = PairConfig {
        id: id.clone(),
        remote: body.remote,
        remote_root: body.remote_root,
        local_root: body.local_root,
        mode: body.mode.unwrap_or(SyncMode::Bidirectional),
        conflict_policy: body.conflict_policy.unwrap_or(ConflictPolicy::KeepBoth),
        ignore_file: body
            .ignore_file
            .unwrap_or_else(|| ".cloudallignore".to_owned()),
        enabled: true,
        extra: toml::Table::new(),
    };
    config.pairs.push(pair.clone());
    config
        .save(&state.paths.config_file)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    state
        .db
        .lock()
        .await
        .upsert_pair(&pair, now_ms())
        .map_err(|error| ApiError::internal(error.to_string()))?;
    PairDb::open(&state.paths.pair_db(&pair.id))
        .map_err(|error| ApiError::internal(error.to_string()))?;
    drop(config);
    state
        .record_event("pair.added", json!({ "pair_id": pair.id }))
        .await;
    Ok(Json(json!({
        "pair_id": pair.id,
        "remote_id": pair.remote,
        "remote_root": pair.remote_root,
        "local_root": pair.local_root,
        "mode": format_mode(pair.mode)
    })))
}

async fn remove_pair(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let mut config = state.config.lock().await;
    let Some(pos) = config.pairs.iter().position(|pair| pair.id == id) else {
        return Err(ApiError::not_found(format!("unknown pair: {id}")));
    };
    config.pairs.remove(pos);
    config
        .save(&state.paths.config_file)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    state
        .db
        .lock()
        .await
        .remove_pair_row(&id)
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let db_path = state.paths.pair_db(&id);
    let _ = fs::remove_file(db_path);
    drop(config);
    state
        .record_event("pair.removed", json!({ "pair_id": id }))
        .await;
    Ok(Json(json!({ "removed": id })))
}

async fn sync_now(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<SyncNowRequest>,
) -> ApiResult<Json<Value>> {
    state.run_sync(body.pair_id).await.map(Json)
}

async fn sync_pause(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<PauseRequest>,
) -> ApiResult<Json<Value>> {
    set_pause(&state, &body, true).await?;
    if let Some(duration) = body.duration_s {
        let state_clone = state.clone();
        let request = PauseRequest {
            scope: body.scope.clone(),
            id: body.id.clone(),
            duration_s: None,
        };
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(duration)).await;
            let _ = set_pause(&state_clone, &request, false).await;
        });
    }
    Ok(Json(json!({
        "scope": body.scope,
        "id": body.id,
        "paused": true,
        "duration_s": body.duration_s
    })))
}

async fn sync_resume(
    State(state): State<Arc<DaemonState>>,
    Json(body): Json<PauseRequest>,
) -> ApiResult<Json<Value>> {
    set_pause(&state, &body, false).await?;
    Ok(Json(json!({
        "scope": body.scope,
        "id": body.id,
        "paused": false
    })))
}

async fn set_pause(state: &Arc<DaemonState>, body: &PauseRequest, paused: bool) -> ApiResult<()> {
    let mut state_pause = state.pause.lock().await;
    match body.scope.as_str() {
        "all" => state_pause.all = paused,
        "pair" => {
            let id = body
                .id
                .as_ref()
                .ok_or_else(|| ApiError::bad_request("id is required for scope=pair"))?;
            if paused {
                state_pause.pairs.insert(id.clone());
            } else {
                state_pause.pairs.remove(id);
            }
        }
        "remote" => {
            let id = body
                .id
                .as_ref()
                .ok_or_else(|| ApiError::bad_request("id is required for scope=remote"))?;
            if paused {
                state_pause.remotes.insert(id.clone());
            } else {
                state_pause.remotes.remove(id);
            }
        }
        other => {
            return Err(ApiError::bad_request(format!(
                "unknown pause scope: {other}"
            )))
        }
    }
    drop(state_pause);
    state
        .record_event(
            if paused {
                "sync.paused"
            } else {
                "sync.resumed"
            },
            json!({"scope": body.scope, "id": body.id}),
        )
        .await;
    Ok(())
}

async fn list_events(
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<EventsQuery>,
) -> Json<Value> {
    let events = state.events.lock().await;
    let items: Vec<Value> = events
        .iter()
        .filter(|event| event.seq > query.since)
        .map(|event| {
            json!({
                "seq": event.seq,
                "ts": event.ts,
                "method": event.method,
                "params": event.params
            })
        })
        .collect();
    let latest = events.back().map(|event| event.seq).unwrap_or(0);
    Json(json!({
        "since": query.since,
        "latest_seq": latest,
        "items": items
    }))
}

async fn shutdown(State(state): State<Arc<DaemonState>>) -> Json<Value> {
    state.shutdown.notify_waiters();
    Json(json!({ "ok": true }))
}

async fn start_remote_auth(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let remote = state
        .config
        .lock()
        .await
        .remote(&id)
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("unknown remote: {id}")))?;
    if remote.kind != ProviderKind::Gdrive {
        return Err(ApiError::bad_request(
            "OAuth is only implemented for gdrive remotes",
        ));
    }
    let options = gdrive_options_from_remote(&remote);
    if options.client_id.is_none() {
        return Err(ApiError::bad_request(
            "Google Drive client_id is not configured; set options.client_id or CLOUDALL_GDRIVE_CLIENT_ID",
        ));
    }
    let port = redirect_port(&remote);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|error| {
            ApiError::internal(format!("failed to bind OAuth callback port: {error}"))
        })?;
    let local = listener
        .local_addr()
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let redirect_uri = format!("http://{local}{CALLBACK_PATH}");
    let pkce = generate_pkce();
    let auth_url = build_auth_url(&options, &redirect_uri, &pkce)
        .map_err(|error| ApiError::bad_request(error.to_string()))?;
    let flow_id = pkce.state.clone();
    let flow = AuthFlowState {
        flow_id: flow_id.clone(),
        remote_id: remote.id.clone(),
        status: "pending".to_owned(),
        auth_url: auth_url.clone(),
        redirect_uri: redirect_uri.clone(),
        error: None,
        created_at_ms: now_ms(),
    };
    state.auth_flows.lock().await.insert(flow_id.clone(), flow);

    let (params_rx, shutdown_tx) = spawn_callback_server(listener);
    let state_task = state.clone();
    let flow_id_task = flow_id.clone();
    let secret_ref = remote.secret_ref.clone();
    let remote_id = remote.id.clone();
    let redirect_uri_task = redirect_uri.clone();
    tokio::spawn(async move {
        let params_result = tokio::time::timeout(Duration::from_secs(300), params_rx).await;
        let _ = shutdown_tx.send(());
        let outcome: Result<(), String> = match params_result {
            Err(_) => Err("authentication timed out".to_owned()),
            Ok(Err(_)) => Err("callback channel closed".to_owned()),
            Ok(Ok(params)) => {
                if let Some(error) = params.get("error") {
                    Err(format!("Google OAuth error: {error}"))
                } else if params.get("state").map(String::as_str) != Some(pkce.state.as_str()) {
                    Err("OAuth state mismatch".to_owned())
                } else if let Some(code) = params.get("code") {
                    match exchange_code_with_default_client(
                        &options,
                        &redirect_uri_task,
                        code,
                        &pkce.verifier,
                    )
                    .await
                    {
                        Ok(tokens) => serde_json::to_string(&tokens)
                            .map_err(|error| error.to_string())
                            .and_then(|raw| state_task.secrets.set(&secret_ref, &raw))
                            .map_err(|error| format!("failed to store token: {error}")),
                        Err(error) => Err(format!("token exchange failed: {error}")),
                    }
                } else {
                    Err("OAuth callback missing code".to_owned())
                }
            }
        };
        {
            let mut flows = state_task.auth_flows.lock().await;
            if let Some(flow) = flows.get_mut(&flow_id_task) {
                match &outcome {
                    Ok(()) => {
                        flow.status = "completed".to_owned();
                        flow.error = None;
                    }
                    Err(error) => {
                        flow.status = "failed".to_owned();
                        flow.error = Some(error.clone());
                    }
                }
            }
        }
        match outcome {
            Ok(()) => {
                state_task
                    .record_event(
                        "auth.completed",
                        json!({"flow_id": flow_id_task, "remote_id": remote_id}),
                    )
                    .await;
            }
            Err(error) => {
                state_task
                    .record_event(
                        "auth.failed",
                        json!({
                            "flow_id": flow_id_task,
                            "remote_id": remote_id,
                            "error": error
                        }),
                    )
                    .await;
            }
        }
    });

    Ok(Json(json!({
        "flow_id": flow_id,
        "remote_id": remote.id,
        "auth_url": auth_url,
        "redirect_uri": redirect_uri,
        "expires_at_ms": now_ms() + 300_000
    })))
}

async fn auth_status(
    State(state): State<Arc<DaemonState>>,
    Path(flow_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let flow = state
        .auth_flows
        .lock()
        .await
        .get(&flow_id)
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("unknown auth flow: {flow_id}")))?;
    Ok(Json(json!(flow)))
}

async fn remove_remote_auth(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let remote = state
        .config
        .lock()
        .await
        .remote(&id)
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("unknown remote: {id}")))?;
    state
        .secrets
        .delete(&remote.secret_ref)
        .map_err(ApiError::internal)?;
    state
        .record_event("auth.removed", json!({"remote_id": id}))
        .await;
    Ok(Json(json!({ "remote_id": id, "authenticated": false })))
}

fn format_mode(mode: SyncMode) -> &'static str {
    match mode {
        SyncMode::Bidirectional => "bidirectional",
        SyncMode::MirrorUpload => "mirror_upload",
        SyncMode::MirrorDownload => "mirror_download",
        SyncMode::OneWayArchive => "one_way_archive",
    }
}

fn format_conflict(policy: ConflictPolicy) -> &'static str {
    match policy {
        ConflictPolicy::KeepBoth => "keep_both",
        ConflictPolicy::PreferLocal => "prefer_local",
        ConflictPolicy::PreferRemote => "prefer_remote",
        ConflictPolicy::ManualQueue => "manual_queue",
    }
}

pub fn router(state: Arc<DaemonState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/v1/status", get(status))
        .route("/api/v1/remotes", get(list_remotes).post(add_remote))
        .route("/api/v1/remotes/{id}", delete(remove_remote))
        .route("/api/v1/remotes/{id}/auth/start", post(start_remote_auth))
        .route("/api/v1/remotes/{id}/auth", delete(remove_remote_auth))
        .route("/api/v1/auth/{flow_id}", get(auth_status))
        .route("/api/v1/pairs", get(list_pairs).post(add_pair))
        .route("/api/v1/pairs/{id}", delete(remove_pair))
        .route("/api/v1/sync/now", post(sync_now))
        .route("/api/v1/sync/pause", post(sync_pause))
        .route("/api/v1/sync/resume", post(sync_resume))
        .route("/api/v1/events", get(list_events))
        .route("/api/v1/shutdown", post(shutdown))
        .with_state(state)
}

fn spawn_poll_loop(state: Arc<DaemonState>) {
    tokio::spawn(async move {
        loop {
            let interval_ms = {
                let config = state.config.lock().await;
                config.daemon.poll_interval_ms()
            };
            tokio::time::sleep(std::time::Duration::from_millis(interval_ms)).await;
            let pairs: Vec<String> = {
                let config = state.config.lock().await;
                config
                    .pairs
                    .iter()
                    .filter(|pair| pair.enabled)
                    .map(|pair| pair.id.clone())
                    .collect()
            };
            for pair_id in pairs {
                let _ = state.run_sync(Some(pair_id)).await;
            }
        }
    });
}

/// Handle for a daemon running on its own background OS thread + tokio runtime.
pub struct RunningDaemon {
    pub base_url: String,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RunningDaemon {
    /// Starts the HTTP daemon in a background thread. `addr` overrides the
    /// configured `daemon.listen`; use `127.0.0.1:0` for an ephemeral port.
    pub fn spawn(paths: Paths, addr: Option<String>) -> io::Result<Self> {
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<io::Result<String>>(1);
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("cloudalld-http".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let state = match DaemonState::load(paths) {
                        Ok(state) => state,
                        Err(error) => {
                            let _ = ready_tx.send(Err(error));
                            return;
                        }
                    };
                    let listen = addr.unwrap_or_default();
                    let listen = if listen.is_empty() {
                        state.config.lock().await.daemon.listen.clone()
                    } else {
                        listen
                    };
                    let listener = match tokio::net::TcpListener::bind(&listen).await {
                        Ok(listener) => listener,
                        Err(error) => {
                            let _ = ready_tx.send(Err(error));
                            return;
                        }
                    };
                    let local = match listener.local_addr() {
                        Ok(local) => local,
                        Err(error) => {
                            let _ = ready_tx.send(Err(error));
                            return;
                        }
                    };
                    spawn_poll_loop(state.clone());
                    let _ = ready_tx.send(Ok(format!("http://{local}")));
                    let app = router(state.clone());
                    let shutdown_signal = state.clone();
                    let serve = axum::serve(listener, app).with_graceful_shutdown(async move {
                        tokio::select! {
                            _ = shutdown_rx => {},
                            _ = shutdown_signal.shutdown.notified() => {},
                        }
                    });
                    if let Err(error) = serve.await {
                        eprintln!("cloudalld HTTP server error: {error}");
                    }
                });
            })?;
        let base_url = ready_rx
            .recv()
            .map_err(|_| io::Error::other("daemon thread exited early"))??;
        Ok(Self {
            base_url,
            shutdown: Some(shutdown_tx),
            thread: Some(thread),
        })
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Runs the daemon until Ctrl-C / shutdown. Used by the standalone binary.
pub async fn run_until_shutdown(paths: Paths, addr: Option<String>) -> io::Result<()> {
    let state = DaemonState::load(paths)?;
    let listen = addr.unwrap_or_default();
    let listen = if listen.is_empty() {
        state.config.lock().await.daemon.listen.clone()
    } else {
        listen
    };
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    let local = listener.local_addr()?;
    println!(
        "cloudalld {} listening on http://{local}",
        env!("CARGO_PKG_VERSION")
    );
    spawn_poll_loop(state.clone());
    let shutdown_state = state.clone();
    let app = router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = shutdown_state.shutdown.notified() => {},
                _ = tokio::signal::ctrl_c() => {},
            }
        })
        .await?;
    Ok(())
}
