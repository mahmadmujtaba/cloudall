//! Pair reconciliation engine. Operates on the provider abstraction and the
//! per-pair base-state database.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cloudall_core::hash::{md5_bytes, md5_file, sha256_bytes, sha256_file};
use cloudall_core::merge::{decide, Decision, FileState};
use cloudall_core::path::{conflict_copy_path, normalize_rel, remote_key};
use cloudall_core::ConflictPolicy;
use cloudall_providers::{CloudProvider, HashStrategy, RemoteEntry};
use serde::Serialize;

use crate::config::{PairConfig, Paths};
use crate::db::{next_node_id, now_ms, BaseNode, PairDb};

#[derive(Clone, Debug, Serialize)]
pub struct EngineEvent {
    pub pair_id: String,
    pub rel_path: String,
    pub op: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SyncSummary {
    pub items_synced: usize,
    pub conflicts: usize,
    pub errors: usize,
}

#[derive(Clone, Debug)]
struct LocalEntry {
    size: u64,
    hash: String,
    modified_ms: i64,
}

fn modified_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn hash_file(path: &Path, strategy: HashStrategy) -> io::Result<String> {
    match strategy {
        HashStrategy::Md5 => md5_file(path),
        _ => sha256_file(path),
    }
}

fn hash_bytes(bytes: &[u8], strategy: HashStrategy) -> String {
    match strategy {
        HashStrategy::Md5 => md5_bytes(bytes),
        _ => sha256_bytes(bytes),
    }
}

fn scan_local_dir(
    root: &Path,
    dir: &Path,
    rel_prefix: &str,
    temp_suffix: &str,
    ignore_file: &str,
    strategy: HashStrategy,
    out: &mut HashMap<String, LocalEntry>,
) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ignore_file || name.ends_with(temp_suffix) || name == ".cloudall-trash" {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata()?;
        let rel = if rel_prefix.is_empty() {
            name
        } else {
            format!("{rel_prefix}/{name}")
        };
        if meta.is_dir() {
            scan_local_dir(root, &path, &rel, temp_suffix, ignore_file, strategy, out)?;
        } else if meta.is_file() {
            let hash = hash_file(&path, strategy)?;
            out.insert(
                rel,
                LocalEntry {
                    size: meta.len(),
                    hash,
                    modified_ms: modified_ms(&meta),
                },
            );
        }
    }
    let _ = root;
    Ok(())
}

fn scan_local(
    root: &Path,
    temp_suffix: &str,
    ignore_file: &str,
    strategy: HashStrategy,
) -> io::Result<HashMap<String, LocalEntry>> {
    fs::create_dir_all(root)?;
    let mut out = HashMap::new();
    scan_local_dir(root, root, "", temp_suffix, ignore_file, strategy, &mut out)?;
    Ok(out)
}

fn strip_remote_root(entry_path: &str, remote_root: &str) -> Option<String> {
    let root = normalize_rel(remote_root);
    if root.is_empty() {
        return Some(entry_path.to_owned());
    }
    let prefix = format!("{root}/");
    entry_path.strip_prefix(&prefix).map(str::to_owned)
}

fn write_local(root: &Path, rel: &str, bytes: &[u8]) -> io::Result<()> {
    let path = root.join(normalize_rel(rel));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}

fn read_local(root: &Path, rel: &str) -> io::Result<Vec<u8>> {
    fs::read(root.join(normalize_rel(rel)))
}

fn move_to_trash(paths: &Paths, pair_id: &str, local_root: &Path, rel: &str) -> io::Result<()> {
    let source = local_root.join(normalize_rel(rel));
    if !source.exists() {
        return Ok(());
    }
    let dest = paths.trash_dir.join(pair_id).join(normalize_rel(rel));
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(&source, &dest).is_err() {
        fs::copy(&source, &dest)?;
        fs::remove_file(&source)?;
    }
    Ok(())
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "host".to_owned())
}

pub async fn run_cycle(
    paths: &Paths,
    pair: &PairConfig,
    provider: &dyn CloudProvider,
    emit: &mut (dyn FnMut(EngineEvent) + Send),
) -> Result<SyncSummary, String> {
    let local_root = PathBuf::from(&pair.local_root);
    let db = PairDb::open(&paths.pair_db(&pair.id)).map_err(|error| error.to_string())?;
    let base = db.load_nodes().map_err(|error| error.to_string())?;
    let temp_suffix = ".cloudall-tmp";
    let strategy = provider.hash_strategy();
    let local = scan_local(&local_root, temp_suffix, &pair.ignore_file, strategy)
        .map_err(|error| format!("local scan failed: {error}"))?;

    let remote_entries = provider
        .scan()
        .await
        .map_err(|error| format!("remote scan failed: {error}"))?;
    let remote: HashMap<String, RemoteEntry> = remote_entries
        .into_iter()
        .filter(|entry| !entry.is_dir)
        .filter_map(|entry| {
            strip_remote_root(&entry.rel_path, &pair.remote_root).map(|rel| (rel, entry))
        })
        .collect();

    let mut summary = SyncSummary::default();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    keys.extend(base.keys().cloned());
    keys.extend(local.keys().cloned());
    keys.extend(remote.keys().cloned());

    for rel in keys {
        let base_node = base.get(&rel);
        let base_state = base_node.and_then(|node| {
            node.content_hash
                .as_ref()
                .map(|hash| FileState::new(node.size, hash.clone()))
        });
        let local_entry = local.get(&rel);
        let local_state = local_entry.map(|entry| FileState::new(entry.size, entry.hash.clone()));
        let remote_entry = remote.get(&rel);
        let remote_state = remote_entry.and_then(|entry| {
            entry
                .content_hash
                .as_ref()
                .map(|hash| FileState::new(entry.size, hash.clone()))
        });

        let decision = decide(
            base_state.as_ref(),
            local_state.as_ref(),
            remote_state.as_ref(),
        );
        let key = remote_key(&pair.remote_root, &rel);

        let result: Result<(), String> = match decision {
            Decision::Noop => Ok(()),
            Decision::DropBase => db.remove_node(&rel).map_err(|error| error.to_string()),
            Decision::Adopt => {
                if let (Some(local_entry), Some(remote_entry)) = (local_entry, remote_entry) {
                    let hash = local_entry.hash.clone();
                    let _ = remote_entry;
                    let node = BaseNode {
                        id: base_node
                            .map(|node| node.id.clone())
                            .unwrap_or_else(next_node_id),
                        rel_path: rel.clone(),
                        size: local_entry.size,
                        content_hash: Some(hash),
                        local_mtime: Some(local_entry.modified_ms),
                    };
                    db.upsert_node(&node).map_err(|error| error.to_string())
                } else {
                    Ok(())
                }
            }
            Decision::UploadNew | Decision::UploadUpdate => {
                let Some(local_entry) = local_entry else {
                    continue;
                };
                let bytes = read_local(&local_root, &rel)
                    .map_err(|error| format!("read local {rel}: {error}"))?;
                let uploaded = provider
                    .upload(&key, bytes, local_entry.modified_ms)
                    .await
                    .map_err(|error| format!("upload {rel}: {error}"))?;
                let node = BaseNode {
                    id: base_node
                        .map(|node| node.id.clone())
                        .unwrap_or_else(next_node_id),
                    rel_path: rel.clone(),
                    size: local_entry.size,
                    content_hash: Some(
                        uploaded
                            .content_hash
                            .unwrap_or_else(|| local_entry.hash.clone()),
                    ),
                    local_mtime: Some(local_entry.modified_ms),
                };
                db.upsert_node(&node).map_err(|error| error.to_string())?;
                summary.items_synced += 1;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "upload".to_owned(),
                    detail: Some(format!("{} bytes", local_entry.size)),
                });
                Ok(())
            }
            Decision::DownloadNew | Decision::DownloadUpdate => {
                let Some(remote_entry) = remote_entry else {
                    continue;
                };
                let bytes = provider
                    .download(&key)
                    .await
                    .map_err(|error| format!("download {rel}: {error}"))?;
                write_local(&local_root, &rel, &bytes)
                    .map_err(|error| format!("write local {rel}: {error}"))?;
                let meta = fs::metadata(local_root.join(normalize_rel(&rel))).ok();
                let node = BaseNode {
                    id: base_node
                        .map(|node| node.id.clone())
                        .unwrap_or_else(next_node_id),
                    rel_path: rel.clone(),
                    size: bytes.len() as u64,
                    content_hash: Some(hash_bytes(&bytes, strategy)),
                    local_mtime: meta.as_ref().map(modified_ms),
                };
                let _ = remote_entry;
                db.upsert_node(&node).map_err(|error| error.to_string())?;
                summary.items_synced += 1;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "download".to_owned(),
                    detail: Some(format!("{} bytes", bytes.len())),
                });
                Ok(())
            }
            Decision::DeleteRemote => {
                provider
                    .delete(&key)
                    .await
                    .map_err(|error| format!("delete remote {rel}: {error}"))?;
                db.remove_node(&rel).map_err(|error| error.to_string())?;
                summary.items_synced += 1;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "delete_remote".to_owned(),
                    detail: None,
                });
                Ok(())
            }
            Decision::DeleteLocal => {
                move_to_trash(paths, &pair.id, &local_root, &rel)
                    .map_err(|error| format!("trash local {rel}: {error}"))?;
                db.remove_node(&rel).map_err(|error| error.to_string())?;
                summary.items_synced += 1;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "delete_local".to_owned(),
                    detail: None,
                });
                Ok(())
            }
            Decision::ConflictContent => {
                summary.conflicts += 1;
                match pair.conflict_policy {
                    ConflictPolicy::PreferLocal => {
                        let Some(local_entry) = local_entry else {
                            continue;
                        };
                        let bytes = read_local(&local_root, &rel)
                            .map_err(|error| format!("read local {rel}: {error}"))?;
                        provider
                            .upload(&key, bytes, local_entry.modified_ms)
                            .await
                            .map_err(|error| format!("upload {rel}: {error}"))?;
                        db.upsert_node(&BaseNode {
                            id: base_node
                                .map(|node| node.id.clone())
                                .unwrap_or_else(next_node_id),
                            rel_path: rel.clone(),
                            size: local_entry.size,
                            content_hash: Some(local_entry.hash.clone()),
                            local_mtime: Some(local_entry.modified_ms),
                        })
                        .map_err(|error| error.to_string())?;
                        emit(EngineEvent {
                            pair_id: pair.id.clone(),
                            rel_path: rel.clone(),
                            op: "conflict_prefer_local".to_owned(),
                            detail: None,
                        });
                        Ok(())
                    }
                    ConflictPolicy::PreferRemote => {
                        let Some(remote_entry) = remote_entry else {
                            continue;
                        };
                        let bytes = provider
                            .download(&key)
                            .await
                            .map_err(|error| format!("download {rel}: {error}"))?;
                        write_local(&local_root, &rel, &bytes)
                            .map_err(|error| format!("write local {rel}: {error}"))?;
                        let meta = fs::metadata(local_root.join(normalize_rel(&rel))).ok();
                        db.upsert_node(&BaseNode {
                            id: base_node
                                .map(|node| node.id.clone())
                                .unwrap_or_else(next_node_id),
                            rel_path: rel.clone(),
                            size: remote_entry.size,
                            content_hash: remote_entry.content_hash.clone(),
                            local_mtime: meta.as_ref().map(modified_ms),
                        })
                        .map_err(|error| error.to_string())?;
                        emit(EngineEvent {
                            pair_id: pair.id.clone(),
                            rel_path: rel.clone(),
                            op: "conflict_prefer_remote".to_owned(),
                            detail: None,
                        });
                        Ok(())
                    }
                    ConflictPolicy::KeepBoth | ConflictPolicy::ManualQueue => {
                        let Some(remote_entry) = remote_entry else {
                            continue;
                        };
                        let stamp = format!("{}", now_ms());
                        let conflict_rel = conflict_copy_path(&rel, &hostname(), &stamp);
                        move_to_trash(paths, &pair.id, &local_root, &rel)
                            .map_err(|error| format!("preserve local {rel}: {error}"))?;
                        let source = paths.trash_dir.join(&pair.id).join(normalize_rel(&rel));
                        let target = local_root.join(normalize_rel(&conflict_rel));
                        if let Some(parent) = target.parent() {
                            fs::create_dir_all(parent)
                                .map_err(|error| format!("create dir: {error}"))?;
                        }
                        fs::rename(&source, &target)
                            .map_err(|error| format!("write conflict copy: {error}"))?;
                        let bytes = provider
                            .download(&key)
                            .await
                            .map_err(|error| format!("download {rel}: {error}"))?;
                        write_local(&local_root, &rel, &bytes)
                            .map_err(|error| format!("write local {rel}: {error}"))?;
                        let meta = fs::metadata(local_root.join(normalize_rel(&rel))).ok();
                        db.upsert_node(&BaseNode {
                            id: base_node
                                .map(|node| node.id.clone())
                                .unwrap_or_else(next_node_id),
                            rel_path: rel.clone(),
                            size: remote_entry.size,
                            content_hash: remote_entry.content_hash.clone(),
                            local_mtime: meta.as_ref().map(modified_ms),
                        })
                        .map_err(|error| error.to_string())?;
                        emit(EngineEvent {
                            pair_id: pair.id.clone(),
                            rel_path: conflict_rel,
                            op: "conflict_copy".to_owned(),
                            detail: Some(rel.clone()),
                        });
                        Ok(())
                    }
                }
            }
            Decision::RestoreRemote => {
                summary.conflicts += 1;
                let Some(remote_entry) = remote_entry else {
                    continue;
                };
                let bytes = provider
                    .download(&key)
                    .await
                    .map_err(|error| format!("download {rel}: {error}"))?;
                write_local(&local_root, &rel, &bytes)
                    .map_err(|error| format!("write local {rel}: {error}"))?;
                let meta = fs::metadata(local_root.join(normalize_rel(&rel))).ok();
                db.upsert_node(&BaseNode {
                    id: base_node
                        .map(|node| node.id.clone())
                        .unwrap_or_else(next_node_id),
                    rel_path: rel.clone(),
                    size: remote_entry.size,
                    content_hash: remote_entry.content_hash.clone(),
                    local_mtime: meta.as_ref().map(modified_ms),
                })
                .map_err(|error| error.to_string())?;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "restore_remote".to_owned(),
                    detail: None,
                });
                Ok(())
            }
            Decision::ReuploadLocal => {
                summary.conflicts += 1;
                let Some(local_entry) = local_entry else {
                    continue;
                };
                let bytes = read_local(&local_root, &rel)
                    .map_err(|error| format!("read local {rel}: {error}"))?;
                provider
                    .upload(&key, bytes, local_entry.modified_ms)
                    .await
                    .map_err(|error| format!("upload {rel}: {error}"))?;
                db.upsert_node(&BaseNode {
                    id: base_node
                        .map(|node| node.id.clone())
                        .unwrap_or_else(next_node_id),
                    rel_path: rel.clone(),
                    size: local_entry.size,
                    content_hash: Some(local_entry.hash.clone()),
                    local_mtime: Some(local_entry.modified_ms),
                })
                .map_err(|error| error.to_string())?;
                emit(EngineEvent {
                    pair_id: pair.id.clone(),
                    rel_path: rel.clone(),
                    op: "reupload_local".to_owned(),
                    detail: None,
                });
                Ok(())
            }
        };

        if let Err(error) = result {
            summary.errors += 1;
            emit(EngineEvent {
                pair_id: pair.id.clone(),
                rel_path: rel,
                op: "error".to_owned(),
                detail: Some(error),
            });
        }
    }

    Ok(summary)
}
