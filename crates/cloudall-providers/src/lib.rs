//! Provider adapters and the unified [`CloudProvider`] trait.
//!
//! Every remote backend implements the same surface so the sync engine can
//! treat delta/change-stream backends and scan/poll backends uniformly.
//! See `docs/TECHNICAL_DESIGN.md` §7.

#![forbid(unsafe_code)]

pub mod error;
pub mod ftp;
pub mod gdrive;
pub mod mock;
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
    pub server_side_move: bool,
    pub supports_if_match: bool,
    pub supports_locking: bool,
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

/// Metadata for one remote file or directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub id: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: i64,
    pub content_hash: Option<String>,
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

    /// Lists every file and directory below the configured remote root.
    async fn scan(&self) -> Result<Vec<RemoteEntry>, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "scan is not implemented for this provider",
        ))
    }

    /// Downloads a file into memory.
    async fn download(&self, _rel_path: &str) -> Result<Vec<u8>, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "download is not implemented for this provider",
        ))
    }

    /// Uploads or overwrites a file.
    async fn upload(
        &self,
        _rel_path: &str,
        _bytes: Vec<u8>,
        _modified_ms: i64,
    ) -> Result<RemoteEntry, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "upload is not implemented for this provider",
        ))
    }

    /// Creates a directory (idempotent).
    async fn create_dir(&self, _rel_path: &str) -> Result<RemoteEntry, ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "create_dir is not implemented for this provider",
        ))
    }

    /// Deletes a file.
    async fn delete(&self, _rel_path: &str) -> Result<(), ProviderError> {
        Err(ProviderError::new(
            ErrorClass::Unsupported,
            "delete is not implemented for this provider",
        ))
    }
}
