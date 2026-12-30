use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use cloudall_core::hash::md5_bytes;
use cloudall_providers::error::ErrorClass;
use cloudall_providers::gdrive::{
    exchange_code_with_default_client, GdriveOptions, GdriveProvider, GdriveTokenStore,
    GdriveTokens,
};
use cloudall_providers::{CloudProvider, ProviderError};
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

#[derive(Clone)]
struct MockFile {
    id: String,
    name: String,
    mime_type: String,
    parents: Vec<String>,
    bytes: Vec<u8>,
    trashed: bool,
}

struct PendingUpload {
    existing: Option<String>,
    name: String,
    parents: Vec<String>,
}

#[derive(Default)]
struct MockState {
    files: BTreeMap<String, MockFile>,
    sessions: HashMap<String, PendingUpload>,
    next_id: u64,
    next_session: u64,
}

#[derive(Clone)]
struct MockServer {
    state: Arc<AsyncMutex<MockState>>,
}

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

async fn token(body: String) -> Response {
    if body.contains("refresh_token") {
        return Json(json!({
            "access_token": "refreshed-access",
            "refresh_token": "refresh-token",
            "expires_in": 3600,
            "token_type": "Bearer"
        }))
        .into_response();
    }
    if body.contains("code=") {
        return Json(json!({
            "access_token": "access-1",
            "refresh_token": "refresh-1",
            "expires_in": 3600,
            "token_type": "Bearer",
            "scope": "https://www.googleapis.com/auth/drive"
        }))
        .into_response();
    }
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "invalid_grant" })),
    )
        .into_response()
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

fn query_mime(query: &str) -> Option<(&str, &str)> {
    if let Some(pos) = query.find("mimeType != '") {
        let rest = &query[pos + "mimeType != '".len()..];
        return rest.split('\'').next().map(|value| (value, "!="));
    }
    if let Some(pos) = query.find("mimeType = '") {
        let rest = &query[pos + "mimeType = '".len()..];
        return rest.split('\'').next().map(|value| (value, "=="));
    }
    None
}

async fn about() -> Json<Value> {
    Json(json!({
        "user": { "emailAddress": "user@example.com", "displayName": "User" },
        "storageQuota": { "limit": "1000000", "usage": "0" }
    }))
}

async fn list_files(
    State(server): State<MockServer>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let state = server.state.lock().await;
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
            mime.is_none_or(|(value, op)| {
                if op == "!=" {
                    file.mime_type != value
                } else {
                    file.mime_type == value
                }
            })
        })
        .map(file_json)
        .collect();
    Json(json!({ "files": files }))
}

async fn create_folder(State(server): State<MockServer>, Json(body): Json<Value>) -> Response {
    let mut state = server.state.lock().await;
    state.next_id += 1;
    let id = format!("folder-{}", state.next_id);
    let file = MockFile {
        id: id.clone(),
        name: body["name"].as_str().unwrap_or("unnamed").to_owned(),
        mime_type: body["mimeType"].as_str().unwrap_or(FOLDER_MIME).to_owned(),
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

fn session_location(headers: &HeaderMap, session_id: &str) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("127.0.0.1");
    format!("http://{host}/upload-session/{session_id}")
}

async fn start_create_upload(
    State(server): State<MockServer>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut state = server.state.lock().await;
    state.next_session += 1;
    let session_id = format!("session-{}", state.next_session);
    let pending = PendingUpload {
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
    };
    state.sessions.insert(session_id.clone(), pending);
    let location = session_location(&headers, &session_id);
    (StatusCode::OK, [(header::LOCATION, location)]).into_response()
}

async fn start_update_upload(
    State(server): State<MockServer>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut state = server.state.lock().await;
    state.next_session += 1;
    let session_id = format!("session-{}", state.next_session);
    let name = body["name"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| state.files.get(&id).map(|file| file.name.clone()));
    let Some(name) = name else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "file not found" } })),
        )
            .into_response();
    };
    let pending = PendingUpload {
        existing: Some(id),
        name,
        parents: Vec::new(),
    };
    state.sessions.insert(session_id.clone(), pending);
    let location = session_location(&headers, &session_id);
    (StatusCode::OK, [(header::LOCATION, location)]).into_response()
}

async fn put_upload(
    State(server): State<MockServer>,
    Path(session_id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let mut state = server.state.lock().await;
    let Some(pending) = state.sessions.remove(&session_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "session not found" } })),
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
        state.next_id += 1;
        let id = format!("file-{}", state.next_id);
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
            Json(json!({ "error": { "message": "missing file" } })),
        )
            .into_response();
    };
    Json(file_json(file)).into_response()
}

async fn get_file(
    State(server): State<MockServer>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let state = server.state.lock().await;
    let Some(file) = state.files.get(&id).filter(|file| !file.trashed) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "file not found" } })),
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
    State(server): State<MockServer>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let mut state = server.state.lock().await;
    let Some(file) = state.files.get_mut(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": { "message": "file not found" } })),
        )
            .into_response();
    };
    if let Some(trashed) = body["trashed"].as_bool() {
        file.trashed = trashed;
    }
    Json(file_json(file)).into_response()
}

async fn spawn_mock() -> (String, MockServer) {
    let server = MockServer {
        state: Arc::new(AsyncMutex::new(MockState {
            next_id: 100,
            next_session: 0,
            ..MockState::default()
        })),
    };
    let app = Router::new()
        .route("/token", post(token))
        .route("/drive/v3/about", get(about))
        .route("/drive/v3/files", get(list_files).post(create_folder))
        .route("/drive/v3/files/{id}", get(get_file).patch(patch_file))
        .route("/upload/drive/v3/files", post(start_create_upload))
        .route("/upload/drive/v3/files/{id}", patch(start_update_upload))
        .route("/upload-session/{sid}", put(put_upload))
        .with_state(server.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), server)
}

fn options_for(base: &str) -> GdriveOptions {
    GdriveOptions {
        client_id: Some("client-id".to_owned()),
        client_secret: Some("client-secret".to_owned()),
        api_base: format!("{base}/drive/v3"),
        upload_base: format!("{base}/upload/drive/v3"),
        token_url: format!("{base}/token"),
        auth_url: format!("{base}/auth"),
        ..GdriveOptions::default()
    }
}

struct MemTokenStore(Mutex<Option<GdriveTokens>>);

impl GdriveTokenStore for MemTokenStore {
    fn load(&self) -> Result<Option<GdriveTokens>, ProviderError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, tokens: &GdriveTokens) -> Result<(), ProviderError> {
        *self.0.lock().unwrap() = Some(tokens.clone());
        Ok(())
    }
}

fn far_future() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
        + 3_600_000
}

#[tokio::test]
async fn gdrive_provider_round_trips_against_mock_api() {
    let (base, _server) = spawn_mock().await;
    let store = Arc::new(MemTokenStore(Mutex::new(Some(GdriveTokens {
        access_token: "access-1".to_owned(),
        refresh_token: Some("refresh-1".to_owned()),
        expires_at_ms: Some(far_future()),
        token_type: Some("Bearer".to_owned()),
        scope: None,
    }))));
    let provider = GdriveProvider::new(
        options_for(&base),
        store.clone() as Arc<dyn GdriveTokenStore>,
    )
    .unwrap();

    assert_eq!(provider.probe().await.unwrap().root_id, "root");

    let uploaded = provider
        .upload("CloudAll/Docs/hello.txt", b"hello".to_vec(), 0)
        .await
        .unwrap();
    assert_eq!(
        uploaded.content_hash.as_deref(),
        Some("md5:5d41402abc4b2a76b9719d911017c592")
    );
    assert_eq!(uploaded.size, 5);

    let scanned = provider.scan().await.unwrap();
    let file = scanned
        .iter()
        .find(|entry| entry.rel_path == "CloudAll/Docs/hello.txt")
        .expect("uploaded file should be discoverable");
    assert_eq!(
        file.content_hash.as_deref(),
        Some("md5:5d41402abc4b2a76b9719d911017c592")
    );
    assert!(scanned
        .iter()
        .any(|entry| entry.is_dir && entry.rel_path == "CloudAll/Docs"));

    assert_eq!(
        provider.download("CloudAll/Docs/hello.txt").await.unwrap(),
        b"hello"
    );

    let updated = provider
        .upload("CloudAll/Docs/hello.txt", b"hello world".to_vec(), 0)
        .await
        .unwrap();
    assert_eq!(updated.size, 11);
    assert_eq!(
        provider.download("CloudAll/Docs/hello.txt").await.unwrap(),
        b"hello world"
    );

    let folder = provider.create_dir("CloudAll/Empty/Folder").await.unwrap();
    assert!(folder.is_dir);
    assert_eq!(folder.rel_path, "CloudAll/Empty/Folder");

    provider.delete("CloudAll/Docs/hello.txt").await.unwrap();
    let scanned = provider.scan().await.unwrap();
    assert!(!scanned
        .iter()
        .any(|entry| entry.rel_path == "CloudAll/Docs/hello.txt"));
    let error = provider
        .download("CloudAll/Docs/hello.txt")
        .await
        .unwrap_err();
    assert_eq!(error.class, ErrorClass::NotFound);
}

#[tokio::test]
async fn gdrive_provider_refreshes_expired_tokens() {
    let (base, _server) = spawn_mock().await;
    let store = Arc::new(MemTokenStore(Mutex::new(Some(GdriveTokens {
        access_token: "expired".to_owned(),
        refresh_token: Some("refresh-1".to_owned()),
        expires_at_ms: Some(0),
        token_type: Some("Bearer".to_owned()),
        scope: None,
    }))));
    let provider = GdriveProvider::new(
        options_for(&base),
        store.clone() as Arc<dyn GdriveTokenStore>,
    )
    .unwrap();
    provider.probe().await.unwrap();
    assert_eq!(provider.tokens().await.access_token, "refreshed-access");
    let saved = store.0.lock().unwrap().clone().unwrap();
    assert_eq!(saved.access_token, "refreshed-access");
}

#[tokio::test]
async fn gdrive_exchanges_authorization_code() {
    let (base, _server) = spawn_mock().await;
    let options = options_for(&base);
    let tokens = exchange_code_with_default_client(
        &options,
        "http://127.0.0.1:9999/oauth2/callback",
        "auth-code",
        "verifier",
    )
    .await
    .unwrap();
    assert_eq!(tokens.access_token, "access-1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("refresh-1"));
    assert!(tokens.expires_at_ms.unwrap() > far_future() - 10_000);
}
