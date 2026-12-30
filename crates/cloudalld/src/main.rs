//! `cloudalld` — headless CloudAll synchronization daemon.
//!
//! Scaffold entry point. Planned modules and responsibilities are described
//! in `docs/TECHNICAL_DESIGN.md` §3.2 and §4:
//! - config loading and path resolution
//! - IPC server (NDJSON JSON-RPC 2.0) and push channel
//! - pair supervisor, reconcile loop, and transfer pool
//! - OS filesystem watchers with debounce
//! - keyring wrapper, OAuth2 PKCE flows, rate scheduling
//! - diagnostics: redacted logs, event ring, export

use cloudall_core::ProviderKind;

#[tokio::main]
async fn main() {
    let available = [
        ProviderKind::Gdrive,
        ProviderKind::Onedrive,
        ProviderKind::S3,
        ProviderKind::Sftp,
        ProviderKind::Smb,
        ProviderKind::Webdav,
        ProviderKind::Ftp,
    ];

    println!(
        "cloudalld {} (scaffold; planned providers: {})",
        env!("CARGO_PKG_VERSION"),
        available
            .iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
}
