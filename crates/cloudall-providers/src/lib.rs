//! Provider adapters and the unified [`CloudProvider`] trait.
//!
//! Every remote backend implements the same surface so the sync engine can
//! treat delta/change-stream backends and scan/poll backends uniformly.
//! See `docs/TECHNICAL_DESIGN.md` §7.

#![forbid(unsafe_code)]

pub mod error;
pub mod ftp;
pub mod gdrive;
pub mod onedrive;
pub mod s3;
pub mod sftp;
pub mod smb;
pub mod webdav;

pub use error::{ErrorClass, ProviderError};

use async_trait::async_trait;
use cloudall_core::ProviderKind;

/// How content integrity is verified for a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashStrategy {
    Sha256,
    Md5,
    QuickXor,
    EtagOnly,
    MtimeSizeOnly,
}

/// Static capabilities a provider advertises to the sync engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub delta_feed: bool,
    pub atomic_rename: bool,
    pub resumable_upload: bool,
    pub range_download: bool,
    pub trash: bool,
    pub case_sensitive: bool,
    pub max_path_len: Option<u32>,
    pub forbidden_chars: &'static str,
}

/// Result of a successful connectivity/auth probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteInfo {
    pub root_id: String,
}

/// Unified provider contract.
///
/// The full surface (delta/scan, upload sessions, download, rename, delete)
/// is defined in `docs/TECHNICAL_DESIGN.md` §7.1 and is introduced here
/// alongside its first implementations.
#[async_trait]
pub trait CloudProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    fn capabilities(&self) -> Capabilities;

    fn hash_strategy(&self) -> HashStrategy;

    /// Verify connectivity, credentials, and remote root identity.
    async fn probe(&self) -> Result<RemoteInfo, ProviderError>;
}
