//! Google Drive adapter (Personal & Shared Drives) using the Drive REST API.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use cloudall_core::hash::md5_bytes;
use cloudall_core::path::normalize_rel;
use cloudall_core::ProviderKind;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteEntry, RemoteInfo};

pub const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GdriveTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

impl GdriveTokens {
    pub fn is_expired(&self) -> bool {
        self.expires_at_ms
            .is_some_and(|expires| expires <= now_ms() + 60_000)
    }
}

/// Persistence hook for OAuth tokens (keyring in the daemon).
pub trait GdriveTokenStore: Send + Sync {
    fn load(&self) -> Result<Option<GdriveTokens>, ProviderError>;
    fn save(&self, tokens: &GdriveTokens) -> Result<(), ProviderError>;
}

#[derive(Clone, Debug)]
pub struct GdriveOptions {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub api_base: String,
    pub upload_base: String,
    pub token_url: String,
    pub auth_url: String,
    pub scope: String,
    pub shared_drives: bool,
}

impl Default for GdriveOptions {
    fn default() -> Self {
        Self {
            client_id: None,
            client_secret: None,
            api_base: "https://www.googleapis.com/drive/v3".to_owned(),
            upload_base: "https://www.googleapis.com/upload/drive/v3".to_owned(),
            token_url: "https://oauth2.googleapis.com/token".to_owned(),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
            scope: DRIVE_SCOPE.to_owned(),
            shared_drives: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn generate_pkce() -> Pkce {
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = Uuid::new_v4().simple().to_string();
    Pkce {
        verifier,
        challenge,
        state,
    }
}

pub fn build_auth_url(
    options: &GdriveOptions,
    redirect_uri: &str,
    pkce: &Pkce,
) -> Result<String, ProviderError> {
    let client_id = options.client_id.as_deref().ok_or_else(|| {
        ProviderError::new(
            ErrorClass::AuthRequired,
            "Google Drive client_id is not configured",
        )
    })?;
    let mut url = Url::parse(&options.auth_url)
        .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &options.scope)
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("include_granted_scopes", "true")
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &pkce.state);
    }
    Ok(url.to_string())
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut url = Url::parse("http://localhost/").expect("static url");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or_default().to_owned()
}

fn parse_token_response(
    value: Value,
    previous_refresh: Option<String>,
) -> Result<GdriveTokens, ProviderError> {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        let description = value
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Err(ProviderError::new(
            ErrorClass::AuthRequired,
            format!("Google OAuth error: {error} {description}"),
        ));
    }
    let access_token = value
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ProviderError::new(
                ErrorClass::AuthRequired,
                "token response missing access_token",
            )
        })?
        .to_owned();
    let expires_at_ms = value
        .get("expires_in")
        .and_then(Value::as_i64)
        .map(|seconds| now_ms() + seconds * 1000);
    let refresh_token = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or(previous_refresh);
    Ok(GdriveTokens {
        access_token,
        refresh_token,
        expires_at_ms,
        token_type: value
            .get("token_type")
            .and_then(Value::as_str)
            .map(str::to_owned),
        scope: value
            .get("scope")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

pub async fn exchange_code_with_default_client(
    options: &GdriveOptions,
    redirect_uri: &str,
    code: &str,
    code_verifier: &str,
) -> Result<GdriveTokens, ProviderError> {
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|error| ProviderError::new(ErrorClass::Local, error.to_string()))?;
    exchange_code(&client, options, redirect_uri, code, code_verifier).await
}

pub async fn exchange_code(
    client: &Client,
    options: &GdriveOptions,
    redirect_uri: &str,
    code: &str,
    code_verifier: &str,
) -> Result<GdriveTokens, ProviderError> {
    let client_id = options.client_id.as_deref().ok_or_else(|| {
        ProviderError::new(
            ErrorClass::AuthRequired,
            "Google Drive client_id is not configured",
        )
    })?;
    let mut pairs = vec![
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", code_verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(secret) = options.client_secret.as_deref() {
        pairs.push(("client_secret", secret));
    }
    let body = form_body(&pairs);
    let response = client
        .post(&options.token_url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(body)
        .send()
        .await
        .map_err(|error| ProviderError::new(ErrorClass::Transient, error.to_string()))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let value: Value = serde_json::from_str(&text).map_err(|error| {
        ProviderError::new(
            ErrorClass::Protocol,
            format!("invalid token response ({status}): {error}: {text}"),
        )
    })?;
    if !status.is_success() {
        return Err(ProviderError::new(
            ErrorClass::AuthRequired,
            format!("token exchange failed ({status}): {value}"),
        ));
    }
    parse_token_response(value, None)
}

async fn refresh_access_token(
    client: &Client,
    options: &GdriveOptions,
    refresh_token: &str,
) -> Result<GdriveTokens, ProviderError> {
    let client_id = options.client_id.as_deref().ok_or_else(|| {
        ProviderError::new(
            ErrorClass::AuthRequired,
            "Google Drive client_id is not configured",
        )
    })?;
    let mut pairs = vec![
        ("client_id", client_id),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
    ];
    if let Some(secret) = options.client_secret.as_deref() {
        pairs.push(("client_secret", secret));
    }
    let body = form_body(&pairs);
    let response = client
        .post(&options.token_url)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(body)
        .send()
        .await
        .map_err(|error| ProviderError::new(ErrorClass::Transient, error.to_string()))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let value: Value = serde_json::from_str(&text).map_err(|error| {
        ProviderError::new(
            ErrorClass::Protocol,
            format!("invalid refresh response ({status}): {error}: {text}"),
        )
    })?;
    if !status.is_success() {
        return Err(ProviderError::new(
            ErrorClass::AuthRequired,
            format!("token refresh failed ({status}): {value}"),
        ));
    }
    parse_token_response(value, Some(refresh_token.to_owned()))
}

#[derive(Debug, Clone, Deserialize)]
struct GFile {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "mimeType")]
    mime_type: String,
    #[serde(default)]
    parents: Vec<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default, rename = "md5Checksum")]
    md5_checksum: Option<String>,
}

const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const FILE_FIELDS: &str = "id,name,mimeType,parents,size,md5Checksum,modifiedTime,trashed";

#[derive(Default)]
struct DriveCache {
    folders: HashMap<String, String>,
    files: HashMap<String, RemoteEntry>,
}

pub struct GdriveProvider {
    options: GdriveOptions,
    http: Client,
    tokens: Mutex<GdriveTokens>,
    store: Arc<dyn GdriveTokenStore>,
    root_id: String,
    cache: Mutex<DriveCache>,
}

impl GdriveProvider {
    pub fn new(
        options: GdriveOptions,
        store: Arc<dyn GdriveTokenStore>,
    ) -> Result<Self, ProviderError> {
        let tokens = store.load()?.ok_or_else(|| {
            ProviderError::new(
                ErrorClass::AuthRequired,
                "Google Drive account is not authenticated",
            )
        })?;
        Ok(Self {
            options,
            http: Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .map_err(|error| ProviderError::new(ErrorClass::Local, error.to_string()))?,
            tokens: Mutex::new(tokens),
            store,
            root_id: "root".to_owned(),
            cache: Mutex::new(DriveCache::default()),
        })
    }

    pub fn with_http(
        options: GdriveOptions,
        store: Arc<dyn GdriveTokenStore>,
        http: Client,
    ) -> Result<Self, ProviderError> {
        let mut provider = Self::new(options, store)?;
        provider.http = http;
        Ok(provider)
    }

    pub fn options(&self) -> &GdriveOptions {
        &self.options
    }

    pub async fn tokens(&self) -> GdriveTokens {
        self.tokens.lock().await.clone()
    }

    async fn access_token(&self) -> Result<String, ProviderError> {
        {
            let tokens = self.tokens.lock().await;
            if tokens.access_token.is_empty() || tokens.is_expired() {
                if tokens.refresh_token.is_none() {
                    return Err(ProviderError::new(
                        ErrorClass::AuthRequired,
                        "Google Drive access token expired and no refresh token is stored",
                    ));
                }
            } else {
                return Ok(tokens.access_token.clone());
            }
        }
        let mut tokens = self.tokens.lock().await;
        let refresh = tokens.refresh_token.clone().ok_or_else(|| {
            ProviderError::new(
                ErrorClass::AuthRequired,
                "Google Drive access token expired and no refresh token is stored",
            )
        })?;
        let refreshed = refresh_access_token(&self.http, &self.options, &refresh).await?;
        self.store.save(&refreshed)?;
        *tokens = refreshed;
        Ok(tokens.access_token.clone())
    }

    async fn force_refresh(&self) -> Result<(), ProviderError> {
        let mut tokens = self.tokens.lock().await;
        let refresh = tokens
            .refresh_token
            .clone()
            .ok_or_else(|| ProviderError::new(ErrorClass::AuthRequired, "missing refresh token"))?;
        let refreshed = refresh_access_token(&self.http, &self.options, &refresh).await?;
        self.store.save(&refreshed)?;
        *tokens = refreshed;
        Ok(())
    }

    async fn send_auth(
        &self,
        build: impl Fn(&str) -> RequestBuilder,
    ) -> Result<Response, ProviderError> {
        let mut attempted_refresh = false;
        loop {
            let token = self.access_token().await?;
            let response = build(&token)
                .send()
                .await
                .map_err(|error| ProviderError::new(ErrorClass::Transient, error.to_string()))?;
            if response.status() == StatusCode::UNAUTHORIZED && !attempted_refresh {
                attempted_refresh = true;
                self.force_refresh().await?;
                continue;
            }
            if response.status().is_success() {
                return Ok(response);
            }
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(map_status(status, &body));
        }
    }

    fn api_url(&self, path: &str, query: &[(&str, &str)]) -> Result<Url, ProviderError> {
        build_url(&self.options.api_base, path, query)
    }

    fn upload_url(&self, path: &str, query: &[(&str, &str)]) -> Result<Url, ProviderError> {
        build_url(&self.options.upload_base, path, query)
    }

    async fn api_get_json(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<Value, ProviderError> {
        let url = self.api_url(path, query)?;
        let response = self
            .send_auth(|token| self.http.get(url.clone()).bearer_auth(token))
            .await?;
        response.json::<Value>().await.map_err(|error| {
            ProviderError::new(ErrorClass::Protocol, format!("invalid JSON: {error}"))
        })
    }

    async fn lookup_folder_id(&self, rel: &str) -> Result<String, ProviderError> {
        let rel = normalize_rel(rel);
        if rel.is_empty() {
            return Ok(self.root_id.clone());
        }
        if let Some(id) = self.cache.lock().await.folders.get(&rel).cloned() {
            return Ok(id);
        }
        // Fall back to a name lookup under the parent folder.
        let (parent_rel, name) = split_parent(&rel);
        let parent_id = Box::pin(self.lookup_folder_id(parent_rel)).await?;
        let q = format!(
            "name = '{}' and mimeType = '{}' and '{}' in parents and trashed = false",
            escape_query(name),
            FOLDER_MIME,
            escape_query(&parent_id)
        );
        let value = self
            .api_get_json(
                "files",
                &[
                    ("q", q.as_str()),
                    ("fields", "files(id,name)"),
                    ("pageSize", "10"),
                    ("supportsAllDrives", "true"),
                    ("includeItemsFromAllDrives", "true"),
                ],
            )
            .await?;
        let id = value["files"][0]["id"].as_str().ok_or_else(|| {
            ProviderError::new(ErrorClass::NotFound, format!("folder not found: {rel}"))
        })?;
        let id = id.to_owned();
        self.cache.lock().await.folders.insert(rel, id.clone());
        Ok(id)
    }

    async fn lookup_file_id(&self, rel: &str) -> Result<String, ProviderError> {
        let rel = normalize_rel(rel);
        if let Some(entry) = self.cache.lock().await.files.get(&rel) {
            return Ok(entry.id.clone());
        }
        let (parent_rel, name) = split_parent(&rel);
        let parent_id = self.lookup_folder_id(parent_rel).await?;
        let q = format!(
            "name = '{}' and '{}' in parents and trashed = false and mimeType != '{}'",
            escape_query(name),
            escape_query(&parent_id),
            FOLDER_MIME
        );
        let value = self
            .api_get_json(
                "files",
                &[
                    ("q", q.as_str()),
                    ("fields", "files(id,name,mimeType)"),
                    ("pageSize", "10"),
                    ("supportsAllDrives", "true"),
                    ("includeItemsFromAllDrives", "true"),
                ],
            )
            .await?;
        let id = value["files"][0]["id"].as_str().ok_or_else(|| {
            ProviderError::new(ErrorClass::NotFound, format!("file not found: {rel}"))
        })?;
        Ok(id.to_owned())
    }

    async fn ensure_folder_path(&self, rel: &str) -> Result<String, ProviderError> {
        let rel = normalize_rel(rel);
        if rel.is_empty() {
            return Ok(self.root_id.clone());
        }
        let mut parent = self.root_id.clone();
        let mut built = String::new();
        for part in rel.split('/') {
            if !built.is_empty() {
                built.push('/');
            }
            built.push_str(part);
            if let Some(id) = self.cache.lock().await.folders.get(&built).cloned() {
                parent = id;
                continue;
            }
            let metadata = json!({
                "name": part,
                "mimeType": FOLDER_MIME,
                "parents": [parent],
            });
            let url = self.api_url(
                "files",
                &[("supportsAllDrives", "true"), ("fields", FILE_FIELDS)],
            )?;
            let response = self
                .send_auth(|token| {
                    self.http
                        .post(url.clone())
                        .bearer_auth(token)
                        .json(&metadata)
                })
                .await?;
            let value: Value = response
                .json()
                .await
                .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
            let file: GFile = serde_json::from_value(value)
                .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
            self.cache
                .lock()
                .await
                .folders
                .insert(built.clone(), file.id.clone());
            parent = file.id;
        }
        Ok(parent)
    }
}

fn build_url(base: &str, path: &str, query: &[(&str, &str)]) -> Result<Url, ProviderError> {
    let mut url = Url::parse(base)
        .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
    let base_path = url.path().trim_end_matches('/').to_owned();
    let joined = if path.is_empty() {
        base_path
    } else {
        format!("{}/{}", base_path, path.trim_start_matches('/'))
    };
    url.set_path(&joined);
    url.set_query(None);
    {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in query {
            pairs.append_pair(key, value);
        }
    }
    Ok(url)
}

fn split_parent(rel: &str) -> (&str, &str) {
    match rel.rsplit_once('/') {
        Some((parent, name)) => (parent, name),
        None => ("", rel),
    }
}

fn escape_query(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "\\'")
}

fn map_status(status: StatusCode, body: &str) -> ProviderError {
    let class = match status.as_u16() {
        401 => ErrorClass::AuthRequired,
        403 | 429 => ErrorClass::RateLimited,
        404 => ErrorClass::NotFound,
        409 => ErrorClass::Conflict,
        408 | 500..=599 => ErrorClass::Transient,
        _ => ErrorClass::Protocol,
    };
    let body: String = body.chars().take(300).collect();
    let message = if body.is_empty() {
        format!("Google Drive API returned {status}")
    } else {
        format!("Google Drive API {status}: {body}")
    };
    ProviderError::new(class, message)
}

fn file_size(file: &GFile) -> u64 {
    file.size
        .as_deref()
        .and_then(|size| size.parse::<u64>().ok())
        .unwrap_or(0)
}

#[async_trait]
impl CloudProvider for GdriveProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Gdrive
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            delta_feed: true,
            atomic_rename: true,
            resumable_upload: true,
            range_download: true,
            server_side_move: true,
            supports_if_match: true,
            supports_locking: false,
            trash: true,
            case_sensitive: true,
            max_path_len: None,
            forbidden_chars: "/",
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::Md5
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        let _ = self
            .api_get_json(
                "about",
                &[("fields", "user(emailAddress,displayName),storageQuota")],
            )
            .await?;
        Ok(RemoteInfo {
            root_id: self.root_id.clone(),
        })
    }

    async fn scan(&self) -> Result<Vec<RemoteEntry>, ProviderError> {
        let mut files: Vec<GFile> = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let mut query: Vec<(&str, &str)> = vec![
                ("q", "trashed = false"),
                (
                    "fields",
                    "nextPageToken, files(id,name,mimeType,parents,size,md5Checksum,modifiedTime)",
                ),
                ("pageSize", "1000"),
                ("supportsAllDrives", "true"),
                ("includeItemsFromAllDrives", "true"),
            ];
            let corpora = if self.options.shared_drives {
                "allDrives"
            } else {
                "user"
            };
            query.push(("corpora", corpora));
            if let Some(token) = page_token.as_deref() {
                query.push(("pageToken", token));
            }
            let value = self.api_get_json("files", &query).await?;
            if let Some(items) = value.get("files").and_then(Value::as_array) {
                for item in items {
                    if let Ok(file) = serde_json::from_value::<GFile>(item.clone()) {
                        files.push(file);
                    }
                }
            }
            page_token = value
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if page_token.is_none() {
                break;
            }
        }

        files.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));

        let mut children: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, file) in files.iter().enumerate() {
            for parent in &file.parents {
                children.entry(parent.clone()).or_default().push(idx);
            }
        }

        let mut entries = Vec::new();
        let mut folders = HashMap::new();
        let mut file_cache = HashMap::new();
        let mut queue: VecDeque<(String, String)> = VecDeque::new();
        queue.push_back((self.root_id.clone(), String::new()));
        while let Some((folder_id, prefix)) = queue.pop_front() {
            let Some(child_indices) = children.get(&folder_id) else {
                continue;
            };
            for &idx in child_indices {
                let file = &files[idx];
                let rel = if prefix.is_empty() {
                    file.name.clone()
                } else {
                    format!("{prefix}/{}", file.name)
                };
                let rel = normalize_rel(&rel);
                if rel.is_empty() {
                    continue;
                }
                if file.mime_type == FOLDER_MIME {
                    folders.insert(rel.clone(), file.id.clone());
                    entries.push(RemoteEntry {
                        id: file.id.clone(),
                        rel_path: rel.clone(),
                        is_dir: true,
                        size: 0,
                        modified_ms: 0,
                        content_hash: None,
                    });
                    queue.push_back((file.id.clone(), rel));
                } else {
                    if file.mime_type.starts_with("application/vnd.google-apps.") {
                        // Google Docs/Sheets/Slides have no binary MD5 and are
                        // skipped until export rules are configured.
                        continue;
                    }
                    entries.push(RemoteEntry {
                        id: file.id.clone(),
                        rel_path: rel.clone(),
                        is_dir: false,
                        size: file_size(file),
                        modified_ms: 0,
                        content_hash: file.md5_checksum.as_ref().map(|hash| format!("md5:{hash}")),
                    });
                    file_cache.insert(rel, entries.last().cloned().expect("just pushed"));
                }
            }
        }

        let mut cache = self.cache.lock().await;
        cache.folders = folders;
        cache.files = file_cache;
        Ok(entries)
    }

    async fn download(&self, rel_path: &str) -> Result<Vec<u8>, ProviderError> {
        let id = self.lookup_file_id(rel_path).await?;
        let url = self.api_url(
            &format!("files/{id}"),
            &[("alt", "media"), ("supportsAllDrives", "true")],
        )?;
        let response = self
            .send_auth(|token| self.http.get(url.clone()).bearer_auth(token))
            .await?;
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| ProviderError::new(ErrorClass::Transient, error.to_string()))
    }

    async fn upload(
        &self,
        rel_path: &str,
        bytes: Vec<u8>,
        _modified_ms: i64,
    ) -> Result<RemoteEntry, ProviderError> {
        let rel = normalize_rel(rel_path);
        let (parent_rel, name) = split_parent(&rel);
        let parent_id = self.ensure_folder_path(parent_rel).await?;
        let existing_id = self.lookup_file_id(&rel).await.ok();

        let metadata = match &existing_id {
            Some(_) => json!({ "name": name }),
            None => json!({ "name": name, "parents": [parent_id] }),
        };
        let resumable_path = match &existing_id {
            Some(id) => format!("files/{id}"),
            None => "files".to_owned(),
        };
        let url = self.upload_url(
            &resumable_path,
            &[
                ("uploadType", "resumable"),
                ("supportsAllDrives", "true"),
                ("fields", FILE_FIELDS),
            ],
        )?;
        let len = bytes.len().to_string();
        let updating = existing_id.is_some();
        let response = self
            .send_auth(|token| {
                let builder = if updating {
                    self.http.patch(url.clone())
                } else {
                    self.http.post(url.clone())
                };
                builder
                    .bearer_auth(token)
                    .header("X-Upload-Content-Type", "application/octet-stream")
                    .header("X-Upload-Content-Length", len.as_str())
                    .json(&metadata)
            })
            .await?;
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .ok_or_else(|| {
                ProviderError::new(
                    ErrorClass::Protocol,
                    "resumable upload missing Location header",
                )
            })?;
        let token = self.access_token().await?;
        let response = self
            .http
            .put(&location)
            .bearer_auth(&token)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(bytes.clone())
            .send()
            .await
            .map_err(|error| ProviderError::new(ErrorClass::Transient, error.to_string()))?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(map_status(status, &body));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
        let file: GFile = serde_json::from_value(value)
            .map_err(|error| ProviderError::new(ErrorClass::Protocol, error.to_string()))?;
        let content_hash = file
            .md5_checksum
            .map(|hash| format!("md5:{hash}"))
            .unwrap_or_else(|| md5_bytes(&bytes));
        let entry = RemoteEntry {
            id: file.id,
            rel_path: rel.clone(),
            is_dir: false,
            size: bytes.len() as u64,
            modified_ms: now_ms(),
            content_hash: Some(content_hash),
        };
        self.cache.lock().await.files.insert(rel, entry.clone());
        Ok(entry)
    }

    async fn create_dir(&self, rel_path: &str) -> Result<RemoteEntry, ProviderError> {
        let rel = normalize_rel(rel_path);
        let id = self.ensure_folder_path(&rel).await?;
        Ok(RemoteEntry {
            id,
            rel_path: rel,
            is_dir: true,
            size: 0,
            modified_ms: now_ms(),
            content_hash: None,
        })
    }

    async fn delete(&self, rel_path: &str) -> Result<(), ProviderError> {
        let rel = normalize_rel(rel_path);
        let id = match self.lookup_file_id(&rel).await {
            Ok(id) => id,
            Err(error) if error.class == ErrorClass::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let url = self.api_url(
            &format!("files/{id}"),
            &[("supportsAllDrives", "true"), ("fields", "id")],
        )?;
        let response = self
            .send_auth(|token| {
                self.http
                    .patch(url.clone())
                    .bearer_auth(token)
                    .json(&json!({ "trashed": true }))
            })
            .await?;
        let _ = response;
        let mut cache = self.cache.lock().await;
        cache.files.remove(&rel);
        let prefix = format!("{rel}/");
        cache.folders.remove(&rel);
        cache.files.retain(|path, _| !path.starts_with(&prefix));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_shape() {
        let pkce = generate_pkce();
        assert!((43..=128).contains(&pkce.verifier.len()));
        assert!(!pkce.challenge.contains('='));
        assert_eq!(pkce.state.len(), 32);
    }

    #[test]
    fn auth_url_contains_pkce_parameters() {
        let options = GdriveOptions {
            client_id: Some("client-123".to_owned()),
            ..GdriveOptions::default()
        };
        let pkce = Pkce {
            verifier: "verifier".to_owned(),
            challenge: "challenge".to_owned(),
            state: "state".to_owned(),
        };
        let url = build_auth_url(&options, "http://127.0.0.1:9999/oauth2/callback", &pkce).unwrap();
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("client_id=client-123"));
        assert!(url.contains("code_challenge=challenge"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("state=state"));
    }
}
