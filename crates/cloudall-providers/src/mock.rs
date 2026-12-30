//! Filesystem-backed mock provider used by the daemon until real adapters
//! are implemented. The remote root is a local directory; the REST API,
//! sync engine, and state store behave identically to a real provider.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use cloudall_core::hash::sha256_file;
use cloudall_core::path::normalize_rel;
use cloudall_core::ProviderKind;

use crate::error::ErrorClass;
use crate::{Capabilities, CloudProvider, HashStrategy, ProviderError, RemoteEntry, RemoteInfo};

pub struct MockProvider {
    kind: ProviderKind,
    root: PathBuf,
}

impl MockProvider {
    pub fn new(kind: ProviderKind, root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        Ok(Self { kind, root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, rel_path: &str) -> PathBuf {
        self.root.join(normalize_rel(rel_path))
    }
}

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn io_error(action: &str, path: &Path, error: io::Error) -> ProviderError {
    let class = match error.kind() {
        io::ErrorKind::NotFound => ErrorClass::NotFound,
        io::ErrorKind::PermissionDenied => ErrorClass::Forbidden,
        _ => ErrorClass::Local,
    };
    ProviderError::new(class, format!("{action} {}: {error}", path.display()))
}

impl MockProvider {
    fn scan_dir(
        &self,
        dir: &Path,
        rel_prefix: &str,
        out: &mut Vec<RemoteEntry>,
    ) -> Result<(), ProviderError> {
        let read = fs::read_dir(dir).map_err(|error| io_error("read dir", dir, error))?;
        let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let meta = entry
                .metadata()
                .map_err(|error| io_error("stat", &path, error))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if rel_prefix.is_empty() {
                name
            } else {
                format!("{rel_prefix}/{name}")
            };
            if meta.is_dir() {
                out.push(RemoteEntry {
                    id: rel.clone(),
                    rel_path: rel.clone(),
                    is_dir: true,
                    size: 0,
                    modified_ms: modified_ms(&meta),
                    content_hash: None,
                });
                self.scan_dir(&path, &rel, out)?;
            } else if meta.is_file() {
                let hash = sha256_file(&path).map_err(|error| io_error("hash", &path, error))?;
                out.push(RemoteEntry {
                    id: rel.clone(),
                    rel_path: rel,
                    is_dir: false,
                    size: meta.len(),
                    modified_ms: modified_ms(&meta),
                    content_hash: Some(hash),
                });
            }
        }
        Ok(())
    }
}

#[async_trait]
impl CloudProvider for MockProvider {
    fn kind(&self) -> ProviderKind {
        self.kind
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            delta_feed: false,
            atomic_rename: true,
            resumable_upload: false,
            range_download: false,
            trash: true,
            server_side_move: true,
            case_sensitive: cfg!(not(windows)),
            ..Capabilities::default()
        }
    }

    fn hash_strategy(&self) -> HashStrategy {
        HashStrategy::Sha256
    }

    async fn probe(&self) -> Result<RemoteInfo, ProviderError> {
        fs::create_dir_all(&self.root).map_err(|error| io_error("create", &self.root, error))?;
        let root = fs::canonicalize(&self.root)
            .map_err(|error| io_error("canonicalize", &self.root, error))?;
        Ok(RemoteInfo {
            root_id: root.to_string_lossy().into_owned(),
        })
    }

    async fn scan(&self) -> Result<Vec<RemoteEntry>, ProviderError> {
        let mut entries = Vec::new();
        self.scan_dir(&self.root, "", &mut entries)?;
        Ok(entries)
    }

    async fn download(&self, rel_path: &str) -> Result<Vec<u8>, ProviderError> {
        let path = self.resolve(rel_path);
        fs::read(&path).map_err(|error| io_error("read", &path, error))
    }

    async fn upload(
        &self,
        rel_path: &str,
        bytes: Vec<u8>,
        _modified_ms: i64,
    ) -> Result<RemoteEntry, ProviderError> {
        let rel = normalize_rel(rel_path);
        let path = self.root.join(&rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| io_error("create dir", parent, error))?;
        }
        fs::write(&path, &bytes).map_err(|error| io_error("write", &path, error))?;
        let meta = fs::metadata(&path).map_err(|error| io_error("stat", &path, error))?;
        Ok(RemoteEntry {
            id: rel.clone(),
            rel_path: rel,
            is_dir: false,
            size: meta.len(),
            modified_ms: modified_ms(&meta),
            content_hash: Some(cloudall_core::hash::sha256_bytes(&bytes)),
        })
    }

    async fn create_dir(&self, rel_path: &str) -> Result<RemoteEntry, ProviderError> {
        let rel = normalize_rel(rel_path);
        let path = self.root.join(&rel);
        fs::create_dir_all(&path).map_err(|error| io_error("create dir", &path, error))?;
        let meta = fs::metadata(&path).map_err(|error| io_error("stat", &path, error))?;
        Ok(RemoteEntry {
            id: rel.clone(),
            rel_path: rel,
            is_dir: true,
            size: 0,
            modified_ms: modified_ms(&meta),
            content_hash: None,
        })
    }

    async fn delete(&self, rel_path: &str) -> Result<(), ProviderError> {
        let path = self.resolve(rel_path);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("delete", &path, error)),
        }
    }
}

/// Current wall-clock time in milliseconds since the Unix epoch.
pub fn now_ms_public() -> i64 {
    now_ms()
}
