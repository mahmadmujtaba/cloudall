//! Google OAuth loopback helpers and option parsing.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::Html;
use axum::routing::get;
use axum::Router;
use cloudall_providers::gdrive::GdriveOptions;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, Mutex};

use crate::config::RemoteConfig;

pub const CALLBACK_PATH: &str = "/oauth2/callback";

type CallbackSender = Arc<Mutex<Option<oneshot::Sender<HashMap<String, String>>>>>;

pub fn gdrive_options_from_remote(remote: &RemoteConfig) -> GdriveOptions {
    let mut options = GdriveOptions::default();
    let text = |key: &str| {
        remote
            .options
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::to_owned)
    };
    if let Some(value) = text("client_id")
        .or_else(|| std::env::var("CLOUDALL_GDRIVE_CLIENT_ID").ok())
        .or_else(|| option_env!("CLOUDALL_GDRIVE_CLIENT_ID").map(str::to_owned))
        .filter(|value| !value.trim().is_empty())
    {
        options.client_id = Some(value);
    }
    if let Some(value) = text("client_secret")
        .or_else(|| std::env::var("CLOUDALL_GDRIVE_CLIENT_SECRET").ok())
        .or_else(|| option_env!("CLOUDALL_GDRIVE_CLIENT_SECRET").map(str::to_owned))
        .filter(|value| !value.trim().is_empty())
    {
        options.client_secret = Some(value);
    }
    if let Some(value) = text("api_base").filter(|value| !value.trim().is_empty()) {
        options.api_base = value;
    }
    if let Some(value) = text("upload_base").filter(|value| !value.trim().is_empty()) {
        options.upload_base = value;
    }
    if let Some(value) = text("token_url").filter(|value| !value.trim().is_empty()) {
        options.token_url = value;
    }
    if let Some(value) = text("auth_url").filter(|value| !value.trim().is_empty()) {
        options.auth_url = value;
    }
    if let Some(value) = text("scope").filter(|value| !value.trim().is_empty()) {
        options.scope = value;
    }
    options.shared_drives = match remote.options.get("shared_drives") {
        Some(toml::Value::Boolean(value)) => *value,
        Some(toml::Value::String(value)) => {
            matches!(value.to_ascii_lowercase().as_str(), "all" | "true" | "1")
        }
        _ => false,
    };
    options
}

/// Preferred loopback port (0 = ephemeral) from remote options.
pub fn redirect_port(remote: &RemoteConfig) -> u16 {
    if let Some(value) = remote.options.get("redirect_port") {
        match value {
            toml::Value::Integer(port) => return (*port).clamp(0, 65535) as u16,
            toml::Value::String(text) => {
                if let Ok(port) = text.trim().parse::<u16>() {
                    return port;
                }
            }
            _ => {}
        }
    }
    if let Some(uri) = remote
        .options
        .get("redirect_uri")
        .and_then(toml::Value::as_str)
    {
        let authority = uri
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(uri)
            .split('/')
            .next()
            .unwrap_or_default();
        if let Some((_, port)) = authority.rsplit_once(':') {
            if let Ok(port) = port.parse::<u16>() {
                return port;
            }
        }
    }
    0
}

/// Spawns a one-shot loopback callback listener and returns the channel that
/// receives the query parameters plus a shutdown handle.
pub fn spawn_callback_server(
    listener: TcpListener,
) -> (
    oneshot::Receiver<HashMap<String, String>>,
    oneshot::Sender<()>,
) {
    let (params_tx, params_rx) = oneshot::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let state: CallbackSender = Arc::new(Mutex::new(Some(params_tx)));
    let app = Router::new()
        .route(CALLBACK_PATH, get(callback_handler))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await;
    });
    (params_rx, shutdown_tx)
}

async fn callback_handler(
    State(sender): State<CallbackSender>,
    Query(params): Query<HashMap<String, String>>,
) -> Html<&'static str> {
    if let Some(tx) = sender.lock().await.take() {
        let _ = tx.send(params);
    }
    Html(
        "<!doctype html><html><body style=\"font-family:sans-serif;padding:2rem\">\
         <h2>CloudAll authentication complete</h2>\
         <p>You can close this window and return to CloudAll.</p></body></html>",
    )
}
