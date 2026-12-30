use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, put};
use axum::{Json, Router};
use cloudall_core::hash::md5_bytes;
use cloudalld::{Paths, RunningDaemon};
use serde_json::{json, Value};
use tokio::sync::Mutex;

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct MockFile {
    id: String,
    name: String,
    mime_type: String,
    parents: Vec<String>,
    bytes: Vec<u8>,
    trashed: bool,
}

struct Pending {
    existing: Option<String>,
    name: String,
    parents: Vec<String>,
}

#[derive(Default)]
struct MockState {
    files: BTreeMap<String, MockFile>,
    sessions: HashMap<String, Pending>,
    next: u64,
    next_session: u64,
}

type SharedState = Arc<Mutex<MockState>>;

fn file_json(file: &MockFile) -> Value {
    let mut value = json!({
        "id": file.id,
        "name": file.name,
        "mimeType": file.mime_type,
        "parents": file.parents,
    });
    if file.mime_type != FOLDER_MIME {
        value["size"] = json!(file.bytes.len().to_string());
        let digest = md5_bytes(&file.bytes);
        value["md5Checksum"] = json!(digest.trim_start_matches("md5:"));
    }
    value
}

fn query_name(query: &str) -> Option<&str> {
    query
        .split("name = '")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
}

fn query_parent(query: &str) -> Option<&str> {
    query
        .split(" and '")
        .nth(1)
        .and_then(|rest| rest.split('\'').next())
}

fn query_mime(query: &str) -> Option<(&str, bool)> {
    if let Some(pos) = query.find("mimeType != '") {
        let rest = &query[pos + "mimeType != '".len()..];
        return rest.split('\'').next().map(|value| (value, false));
    }
    if let Some(pos) = query.find("mimeType = '") {
        let rest = &query[pos + "mimeType = '".len()..];
        return rest.split('\'').next().map(|value| (value, true));
    }
    None
}

async fn about() -> Json<Value> {
    Json(json!({"user": {"emailAddress": "user@example.com"}}))
}

async fn list_files(
    State(state): State<SharedState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let state = state.lock().await;
    let query = params.get("q").map(String::as_str).unwrap_or_default();
    let name = query_name(query);
    let parent = query_parent(query);
    let mime = query_mime(query);
    let files: Vec<Value> = state
        .files
        .values()
        .filter(|file| !file.trashed)
        .filter(|file| name.is_none_or(|name| file.name == name))
        .filter(|file| parent.is_none_or(|parent| file.parents.iter().any(|p| p == parent)))
        .filter(|file| {
            mime.is_none_or(|(value, equal)| {
                if equal {
                    file.mime_type == value
                } else {
                    file.mime_type != value
                }
            })
        })
        .map(file_json)
        .collect();
    Json(json!({"files": files}))
}

async fn create_folder(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let mut state = state.lock().await;
    state.next += 1;
    let id = format!("folder-{}", state.next);
    let file = MockFile {
        id: id.clone(),
        name: body["name"].as_str().unwrap_or("unnamed").to_owned(),
        mime_type: FOLDER_MIME.to_owned(),
        parents: body["parents"]
            .as_array()
            .map(|parents| {
                parents
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        bytes: Vec::new(),
        trashed: false,
    };
    let json = file_json(&file);
    state.files.insert(id, file);
    Json(json).into_response()
}

fn location(headers: &HeaderMap, session: &str) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("127.0.0.1");
    format!("http://{host}/upload-session/{session}")
}

async fn start_upload(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut state = state.lock().await;
    state.next_session += 1;
    let session = format!("session-{}", state.next_session);
    state.sessions.insert(
        session.clone(),
        Pending {
            existing: None,
            name: body["name"].as_str().unwrap_or("unnamed").to_owned(),
            parents: body["parents"]
                .as_array()
                .map(|parents| {
                    parents
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        },
    );
    (
        StatusCode::OK,
        [(header::LOCATION, location(&headers, &session))],
    )
        .into_response()
}

async fn start_update(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut state = state.lock().await;
    let Some(existing) = state.files.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": {"message": "not found"}})),
        )
            .into_response();
    };
    let name = body["name"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| existing.name.clone());
    state.next_session += 1;
    let session = format!("session-{}", state.next_session);
    state.sessions.insert(
        session.clone(),
        Pending {
            existing: Some(id),
            name,
            parents: Vec::new(),
        },
    );
    (
        StatusCode::OK,
        [(header::LOCATION, location(&headers, &session))],
    )
        .into_response()
}

async fn put_upload(
    State(state): State<SharedState>,
    Path(session): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let mut state = state.lock().await;
    let Some(pending) = state.sessions.remove(&session) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": {"message": "no session"}})),
        )
            .into_response();
    };
    let id = if let Some(existing) = pending.existing {
        if let Some(file) = state.files.get_mut(&existing) {
            file.name = pending.name;
            file.bytes = body.to_vec();
        }
        existing
    } else {
        state.next += 1;
        let id = format!("file-{}", state.next);
        let file = MockFile {
            id: id.clone(),
            name: pending.name,
            mime_type: "application/octet-stream".to_owned(),
            parents: pending.parents,
            bytes: body.to_vec(),
            trashed: false,
        };
        state.files.insert(id.clone(), file);
        id
    };
    let Some(file) = state.files.get(&id) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": {"message": "missing"}})),
        )
            .into_response();
    };
    Json(file_json(file)).into_response()
}

async fn get_file(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let state = state.lock().await;
    let Some(file) = state.files.get(&id).filter(|file| !file.trashed) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": {"message": "not found"}})),
        )
            .into_response();
    };
    if query.get("alt").map(String::as_str) == Some("media") {
        return (
            [(header::CONTENT_TYPE, "application/octet-stream")],
            file.bytes.clone(),
        )
            .into_response();
    }
    Json(file_json(file)).into_response()
}

async fn patch_file(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let mut state = state.lock().await;
    let Some(file) = state.files.get_mut(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": {"message": "not found"}})),
        )
            .into_response();
    };
    if let Some(trashed) = body["trashed"].as_bool() {
        file.trashed = trashed;
    }
    Json(file_json(file)).into_response()
}

async fn spawn_mock() -> (String, SharedState) {
    let state: SharedState = Arc::new(Mutex::new(MockState {
        next: 100,
        ..MockState::default()
    }));
    let app = Router::new()
        .route("/drive/v3/about", get(about))
        .route("/drive/v3/files", get(list_files).post(create_folder))
        .route("/drive/v3/files/{id}", get(get_file).patch(patch_file))
        .route("/upload/drive/v3/files", axum::routing::post(start_upload))
        .route("/upload/drive/v3/files/{id}", patch(start_update))
        .route("/upload-session/{sid}", put(put_upload))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), state)
}

fn temp_root(name: &str) -> PathBuf {
    let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!(
        "cloudalld-gdrive-{name}-{}-{stamp}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("data")).unwrap();
    root
}

fn post(url: &str, body: Value) -> Value {
    ureq::post(url)
        .send_json(body)
        .unwrap_or_else(|error| panic!("POST {url} failed: {error}"))
        .into_json()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gdrive_remote_syncs_over_rest_with_stored_tokens() {
    let root = temp_root("sync");
    let paths = Paths::from_root(&root);
    let local = root.join("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hello.txt"), b"hello").unwrap();

    let (mock_base, mock_state) = spawn_mock().await;
    assert!(mock_base.starts_with("http://127.0.0.1:"));

    let secret_ref = "cloudall/remotes/gd";
    let tokens = json!({
        "access_token": "access-1",
        "refresh_token": "refresh-1",
        "expires_at_ms": 9_999_999_999_999i64,
        "token_type": "Bearer"
    });
    fs::write(
        root.join("data/secrets.json"),
        json!({ secret_ref: tokens.to_string() }).to_string(),
    )
    .unwrap();

    let daemon = RunningDaemon::spawn(paths.clone(), Some("127.0.0.1:0".to_owned())).unwrap();
    let base = daemon.base_url.clone();

    let remote = post(
        &format!("{base}/api/v1/remotes"),
        json!({
            "id": "gd",
            "kind": "gdrive",
            "display_name": "Google Drive",
            "options": {
                "client_id": "client-id",
                "api_base": format!("{mock_base}/drive/v3"),
                "upload_base": format!("{mock_base}/upload/drive/v3")
            }
        }),
    );
    assert_eq!(remote["remote_id"], "gd");

    let pair = post(
        &format!("{base}/api/v1/pairs"),
        json!({
            "remote": "gd",
            "remote_root": "/CloudAll",
            "local_root": local.to_string_lossy(),
        }),
    );
    let pair_id = pair["pair_id"].as_str().unwrap().to_owned();

    let sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(sync["errors"], 0);
    assert_eq!(sync["items_synced"], 1);
    {
        let state = mock_state.lock().await;
        let file = state
            .files
            .values()
            .find(|file| file.name == "hello.txt")
            .expect("file uploaded to mock drive");
        assert_eq!(file.bytes, b"hello");
    }

    // Local edit updates the remote file in place.
    fs::write(local.join("hello.txt"), b"hello v2").unwrap();
    let sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(sync["errors"], 0);
    {
        let state = mock_state.lock().await;
        let matching: Vec<_> = state
            .files
            .values()
            .filter(|file| file.name == "hello.txt")
            .collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].bytes, b"hello v2");
    }

    // Remote edit downloads locally.
    {
        let mut state = mock_state.lock().await;
        if let Some(file) = state
            .files
            .values_mut()
            .find(|file| file.name == "hello.txt")
        {
            file.bytes = b"from cloud".to_vec();
        }
    }
    let sync = post(
        &format!("{base}/api/v1/sync/now"),
        json!({"pair_id": pair_id}),
    );
    assert_eq!(sync["errors"], 0);
    assert_eq!(
        fs::read_to_string(local.join("hello.txt")).unwrap(),
        "from cloud"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
}
