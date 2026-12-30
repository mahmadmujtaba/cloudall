//! SQLite persistence: control-plane state and per-pair base state.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::config::{Config, PairConfig, RemoteConfig};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Generates a sortable-enough local node identifier (ULID replacement).
pub fn next_node_id() -> String {
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("n{:012x}{seq:06x}", now_ms())
}

#[derive(Clone, Debug, Serialize)]
pub struct PairStatus {
    pub pair_id: String,
    pub state: String,
    pub last_sync_at: Option<i64>,
    pub error: Option<String>,
    pub updated_at: i64,
}

pub struct ControlDb {
    conn: Connection,
}

impl ControlDb {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                 version INTEGER PRIMARY KEY,
                 applied_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS remotes (
                 id TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 display_name TEXT NOT NULL,
                 account TEXT,
                 endpoint TEXT,
                 secret_ref TEXT NOT NULL,
                 options_json TEXT NOT NULL DEFAULT '{}',
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS pairs (
                 id TEXT PRIMARY KEY,
                 remote_id TEXT NOT NULL REFERENCES remotes(id) ON DELETE RESTRICT,
                 remote_root TEXT NOT NULL,
                 local_root TEXT NOT NULL,
                 mode TEXT NOT NULL,
                 conflict_policy TEXT NOT NULL DEFAULT 'keep_both',
                 ignore_file TEXT NOT NULL DEFAULT '.cloudallignore',
                 enabled INTEGER NOT NULL DEFAULT 1,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS pair_status (
                 pair_id TEXT PRIMARY KEY REFERENCES pairs(id) ON DELETE CASCADE,
                 state TEXT NOT NULL,
                 last_full_scan_at INTEGER,
                 last_sync_at INTEGER,
                 delta_cursor TEXT,
                 error_class TEXT,
                 error_message TEXT,
                 updated_at INTEGER NOT NULL
             );",
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (1, ?1)",
            params![now_ms()],
        )?;
        Ok(Self { conn })
    }

    pub fn sync_config(&self, config: &Config) -> rusqlite::Result<()> {
        let now = now_ms();
        for remote in &config.remotes {
            self.upsert_remote(remote, now)?;
        }
        for pair in &config.pairs {
            self.upsert_pair(pair, now)?;
        }
        let remote_ids: Vec<String> = config.remotes.iter().map(|r| r.id.clone()).collect();
        let pair_ids: Vec<String> = config.pairs.iter().map(|p| p.id.clone()).collect();
        for row in self.remote_ids()? {
            if !remote_ids.contains(&row) && !self.pairs_reference(&row)? {
                self.remove_remote_row(&row)?;
            }
        }
        for row in self.pair_ids()? {
            if !pair_ids.contains(&row) {
                self.remove_pair_row(&row)?;
            }
        }
        Ok(())
    }

    fn remote_ids(&self) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT id FROM remotes")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect()
    }

    fn pair_ids(&self) -> rusqlite::Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT id FROM pairs")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect()
    }

    fn pairs_reference(&self, remote_id: &str) -> rusqlite::Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM pairs WHERE remote_id = ?1",
            params![remote_id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn upsert_remote(&self, remote: &RemoteConfig, now: i64) -> rusqlite::Result<()> {
        let options = serde_json::to_string(&remote.options).unwrap_or_else(|_| "{}".to_owned());
        self.conn.execute(
            "INSERT INTO remotes(id, kind, display_name, account, endpoint, secret_ref,
                                 options_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind,
                 display_name = excluded.display_name,
                 account = excluded.account,
                 endpoint = excluded.endpoint,
                 secret_ref = excluded.secret_ref,
                 options_json = excluded.options_json,
                 updated_at = excluded.updated_at",
            params![
                remote.id,
                remote.kind.as_str(),
                remote.display_name,
                remote.account,
                remote.endpoint,
                remote.secret_ref,
                options,
                now
            ],
        )?;
        Ok(())
    }

    pub fn remove_remote_row(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM remotes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn upsert_pair(&self, pair: &PairConfig, now: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO pairs(id, remote_id, remote_root, local_root, mode,
                               conflict_policy, ignore_file, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 remote_id = excluded.remote_id,
                 remote_root = excluded.remote_root,
                 local_root = excluded.local_root,
                 mode = excluded.mode,
                 conflict_policy = excluded.conflict_policy,
                 ignore_file = excluded.ignore_file,
                 enabled = excluded.enabled",
            params![
                pair.id,
                pair.remote,
                pair.remote_root,
                pair.local_root,
                mode_str(pair.mode),
                conflict_str(pair.conflict_policy),
                pair.ignore_file,
                pair.enabled as i64,
                now
            ],
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO pair_status(pair_id, state, updated_at)
             VALUES (?1, 'idle', ?2)",
            params![pair.id, now],
        )?;
        Ok(())
    }

    pub fn remove_pair_row(&self, id: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM pairs WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_pair_status(
        &self,
        pair_id: &str,
        state: &str,
        last_sync_at: Option<i64>,
        error: Option<&str>,
    ) -> rusqlite::Result<()> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO pair_status(pair_id, state, last_sync_at, error_message, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(pair_id) DO UPDATE SET
                 state = excluded.state,
                 last_sync_at = COALESCE(excluded.last_sync_at, pair_status.last_sync_at),
                 error_message = excluded.error_message,
                 updated_at = excluded.updated_at",
            params![pair_id, state, last_sync_at, error, now],
        )?;
        Ok(())
    }

    pub fn pair_status(&self, pair_id: &str) -> rusqlite::Result<Option<PairStatus>> {
        self.conn
            .query_row(
                "SELECT pair_id, state, last_sync_at, error_message, updated_at
                 FROM pair_status WHERE pair_id = ?1",
                params![pair_id],
                |row| {
                    Ok(PairStatus {
                        pair_id: row.get(0)?,
                        state: row.get(1)?,
                        last_sync_at: row.get(2)?,
                        error: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                },
            )
            .optional()
    }

    pub fn all_statuses(&self) -> rusqlite::Result<HashMap<String, PairStatus>> {
        let mut stmt = self.conn.prepare(
            "SELECT pair_id, state, last_sync_at, error_message, updated_at FROM pair_status",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(PairStatus {
                pair_id: row.get(0)?,
                state: row.get(1)?,
                last_sync_at: row.get(2)?,
                error: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let status = row?;
            out.insert(status.pair_id.clone(), status);
        }
        Ok(out)
    }
}

fn mode_str(mode: cloudall_core::SyncMode) -> &'static str {
    match mode {
        cloudall_core::SyncMode::Bidirectional => "bidirectional",
        cloudall_core::SyncMode::MirrorUpload => "mirror_upload",
        cloudall_core::SyncMode::MirrorDownload => "mirror_download",
        cloudall_core::SyncMode::OneWayArchive => "one_way_archive",
    }
}

fn conflict_str(policy: cloudall_core::ConflictPolicy) -> &'static str {
    match policy {
        cloudall_core::ConflictPolicy::KeepBoth => "keep_both",
        cloudall_core::ConflictPolicy::PreferLocal => "prefer_local",
        cloudall_core::ConflictPolicy::PreferRemote => "prefer_remote",
        cloudall_core::ConflictPolicy::ManualQueue => "manual_queue",
    }
}

#[derive(Clone, Debug)]
pub struct BaseNode {
    pub id: String,
    pub rel_path: String,
    pub size: u64,
    pub content_hash: Option<String>,
    pub local_mtime: Option<i64>,
}

pub struct PairDb {
    conn: Connection,
}

impl PairDb {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS nodes (
                 id TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 local_rel_path TEXT NOT NULL UNIQUE,
                 remote_id TEXT,
                 size INTEGER NOT NULL DEFAULT 0,
                 content_hash TEXT,
                 local_mtime INTEGER,
                 remote_mtime INTEGER,
                 sync_state TEXT NOT NULL,
                 deleted INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        Ok(Self { conn })
    }

    pub fn load_nodes(&self) -> rusqlite::Result<HashMap<String, BaseNode>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, local_rel_path, size, content_hash, local_mtime
             FROM nodes WHERE deleted = 0",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(BaseNode {
                id: row.get(0)?,
                rel_path: row.get(1)?,
                size: row.get::<_, i64>(2)? as u64,
                content_hash: row.get(3)?,
                local_mtime: row.get(4)?,
            })
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let node = row?;
            out.insert(node.rel_path.clone(), node);
        }
        Ok(out)
    }

    pub fn upsert_node(&self, node: &BaseNode) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO nodes(id, kind, local_rel_path, remote_id, size, content_hash,
                               local_mtime, sync_state, deleted)
             VALUES (?1, 'file', ?2, ?2, ?3, ?4, ?5, 'synced', 0)
             ON CONFLICT(local_rel_path) DO UPDATE SET
                 size = excluded.size,
                 content_hash = excluded.content_hash,
                 local_mtime = excluded.local_mtime,
                 remote_id = excluded.remote_id,
                 sync_state = 'synced',
                 deleted = 0",
            params![
                node.id,
                node.rel_path,
                node.size as i64,
                node.content_hash,
                node.local_mtime
            ],
        )?;
        Ok(())
    }

    pub fn remove_node(&self, rel_path: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "DELETE FROM nodes WHERE local_rel_path = ?1",
            params![rel_path],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;

    #[test]
    fn pair_db_round_trips_nodes() {
        let root = std::env::temp_dir().join(format!("cloudall-db-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::from_root(&root);
        paths.ensure_dirs().unwrap();
        let db = PairDb::open(&paths.pair_db("p1")).unwrap();
        let node = BaseNode {
            id: "n1".to_owned(),
            rel_path: "a/b.txt".to_owned(),
            size: 12,
            content_hash: Some("sha256:abc".to_owned()),
            local_mtime: Some(42),
        };
        db.upsert_node(&node).unwrap();
        let loaded = db.load_nodes().unwrap();
        assert_eq!(
            loaded["a/b.txt"].content_hash.as_deref(),
            Some("sha256:abc")
        );
        db.remove_node("a/b.txt").unwrap();
        assert!(db.load_nodes().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
