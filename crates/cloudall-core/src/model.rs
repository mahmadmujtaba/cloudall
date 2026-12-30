//! Shared domain types. Field names mirror the persistent schemas in
//! `docs/TECHNICAL_DESIGN.md` §5.3–§5.4.

use serde::{Deserialize, Serialize};

/// Stable CloudAll node identifier (ULID/UUIDv7 string).
pub type NodeId = String;

/// Canonical content hash, formatted as `"<algo>:<hex>"`.
pub type ContentHash = String;

/// Supported remote backend kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Gdrive,
    Onedrive,
    S3,
    Sftp,
    Smb,
    Webdav,
    Ftp,
}

impl ProviderKind {
    /// Config/CLI identifier for this provider kind.
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Gdrive => "gdrive",
            ProviderKind::Onedrive => "onedrive",
            ProviderKind::S3 => "s3",
            ProviderKind::Sftp => "sftp",
            ProviderKind::Smb => "smb",
            ProviderKind::Webdav => "webdav",
            ProviderKind::Ftp => "ftp",
        }
    }
}

/// Node kind in the base-state tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    File,
    Dir,
}

/// Per-node sync state (technical design §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    New,
    Synced,
    LocalDirty,
    RemoteDirty,
    BothDirty,
    Uploading,
    Downloading,
    Conflict,
    PendingDeleteLocal,
    PendingDeleteRemote,
    Deleted,
    Error,
    Ignored,
}

/// Per-pair sync mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    Bidirectional,
    MirrorUpload,
    MirrorDownload,
    OneWayArchive,
}

/// How the engine resolves divergent local and remote changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    KeepBoth,
    PreferLocal,
    PreferRemote,
    ManualQueue,
}

/// A tracked file or directory in a pair's base state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub parent_id: Option<NodeId>,
    pub kind: NodeKind,
    /// Normalized relative path, forward slashes, no root prefix.
    pub local_rel_path: String,
    /// Provider object id (file id, S3 key, remote path, ...).
    pub remote_id: Option<String>,
    pub remote_parent_id: Option<String>,
    /// Provider revision marker: rev, etag, or version.
    pub remote_rev: Option<String>,
    pub size: u64,
    pub content_hash: Option<ContentHash>,
    pub provider_hash: Option<String>,
    pub local_mtime: Option<i64>,
    pub local_inode: Option<u64>,
    pub remote_mtime: Option<i64>,
    pub sync_state: SyncState,
    pub deleted: bool,
}
