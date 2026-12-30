# CloudAll — Technical Design Document

**Companion to:** `cloudall_full_specification.md`
**Document Version:** 1.0
**Status:** Draft for implementation
**Audience:** Rust daemon and GUI engineers, QA / release engineering

---

## 1. Purpose & Scope

This document is the engineering-level elaboration of the product specification. It fixes the
concrete design decisions required to build CloudAll:

- process and thread topology, and why each boundary exists;
- module layout, ownership of state, and dependency direction;
- persistent data model (SQLite DDL, migrations, crash invariants);
- the sync algorithm (decision table, rename detection, conflict and delete pipelines);
- the provider abstraction and per-adapter quirks;
- the IPC contract, CLI contract, and GUI threading rules;
- security design (secret storage, OAuth, transport verification, log redaction);
- performance budgets and the mechanisms that enforce them;
- test strategy, fault-injection matrix, build and release pipeline.

Everything in the product specification remains normative. Where this document adds detail
(schema names, method names, defaults), those details are binding unless amended.

### 1.1 Non-goals for v1.0

- Virtual filesystem placeholders (Windows `CfApi`, macOS `FileProvider`, Linux FUSE).
- Client-side end-to-end encryption vaults.
- Snapshot/rollback of historical versions (checkpoints).
- LAN peer-to-peer transfer, provider plugin SDK.
- Any cloud provider with an official maintained native Linux desktop client.

These are reserved in the design (capability flags, extension points, schema columns) but not
implemented.

---

## 2. Quality Attributes & Budgets

| Attribute | Target | Enforcement mechanism |
| :--- | :--- | :--- |
| Idle daemon RSS | 15–40 MB (scales with queue depth, not file count) | Arena/page-cached DB reads, streaming hashing, bounded channels, no full-tree in-memory index |
| Idle CPU | < 0.5 % (one tick per remote poll interval) | Event-driven watchers; poll backends use configurable interval with jitter |
| Throughput | ≥ 80 MB/s upload and download on loopback-class links | Per-remote connection pool (4), 4 part workers, streaming I/O |
| Hashing | ≥ 400 MB/s per core (SHA-256, SHA-NI) | Parallel chunk workers, multi-hash in a single pass |
| Crash safety | No acknowledged user file loss; no silent divergence | Durable intent outbox, atomic temp-file commit, base-state advance only after verification |
| Secret leakage | Zero plaintext secrets on disk | Keyring-only storage; redaction filter on the tracing layer |
| Scale | 100k nodes per pair; 10k-file soak in CI | Indexed SQLite, paged scans, batched transactions |
| Startup | Daemon ready < 500 ms; IPC handshake < 50 ms | Lazy provider init, schema migration check at boot |
| Platform support | Linux x86_64/ARM64, macOS arm64/x86_64, Windows 10/11 x86_64 | CI matrix per target |

---

## 3. Architecture Overview

### 3.1 Process & ownership boundaries

```mermaid
graph TD
    GUI["CloudAll GUI - Rust egui / eframe"]
    CLI["cloudall CLI - Rust"]
    IPC["Local IPC - Unix socket or Named pipe - NDJSON JSON-RPC 2.0"]
    D["cloudalld - Rust daemon"]
    CORE["cloudall-core - merge, state, history, filters"]
    PROV["cloudall-providers - 7 adapters"]
    KEY["OS Keyring - Secret Service / Keychain / Credential Manager"]
    FS["Local filesystem - watchers and temp/staging"]
    CLOUD["Remote endpoints - Google Drive / Graph / S3 / SFTP / SMB / WebDAV / FTP"]

    GUI --> IPC
    CLI --> IPC
    IPC --> D
    D --> CORE
    D --> PROV
    D --> KEY
    D --> FS
    PROV --> CLOUD
```

Rules:

1. **Only `cloudalld` talks to the network, the keyring, and the sync databases.** GUI and CLI
   are stateless clients that can exit at any time.
2. **GUI never blocks on I/O.** A dedicated worker thread per client owns socket I/O; the
   egui main thread only consumes a synchronised snapshot and wakes via `request_repaint()`.
3. **Crash isolation.** The GUI is not in the data path. A GUI crash cannot corrupt a transfer.
4. **No relay.** Data goes device → provider endpoint directly.

### 3.2 Internal topology of `cloudalld`

```mermaid
graph LR
    subgraph runtime["tokio runtime - N worker threads"]
        IPC["ipc/server - accept, per-conn task"]
        SUP["supervisor - reconcile per pair"]
        ENG["engine - decision, outbox, apply"]
        SCHED["scheduler - rate buckets, windows"]
        XFER["transfer pool - 4 workers, bounded"]
        POLL["remote poller - delta / scan"]
        WATCH["local watcher - debounce"]
    end
    subgraph blocking["spawn_blocking pool"]
        HASH["chunker and multi-hash"]
        FSOPS["fs commit and scan"]
        DB["sqlite - WAL"]
    end
    IPC --> SUP
    SUP --> ENG
    ENG --> XFER
    ENG --> DB
    XFER --> HASH
    XFER --> FSOPS
    WATCH --> SUP
    POLL --> SUP
    SCHED --> XFER
```

Design choices:

- **One reconciliation task per pair**, serialized. This is the primary correctness mechanism:
  no two tasks mutate the same pair's base state concurrently. Transfers run in a shared pool
  but always report back to the pair task that owns the intent.
- **Remote pollers** are per-remote (not per-pair), so an account with two pairs shares one
  delta cursor and one HTTP connection pool.
- **Blocking work** (hashing, directory scans, SQLite calls) is offloaded to
  `spawn_blocking`; the async threads never perform file I/O longer than a metadata syscall.
- **Bounded everything.** Watcher events → `mpsc(4096)`; upload/download queues → semaphores;
  IPC push events → per-connection `mpsc(256)` with drop-oldest for `progress.tick`.
- **Cancellation.** Every pair task holds a `CancellationToken`; `sync.pause` cancels in-flight
  work at the next checkpoint boundary and leaves resumable state in the outbox.

---

## 4. Crate & Module Layout

Matches the specification layout, with internal modules detailed:

```text
cloudall/
├── Cargo.toml                      # workspace, shared deps, profiles
├── rust-toolchain.toml
├── crates/
│   ├── cloudall-core/              # no network, no OS keyring, no IPC
│   │   ├── model/                  # Node, NodeId, ContentHash, RemoteId, PairId
│   │   ├── state/                  # SQLite pools, migrations, base-state repo
│   │   ├── merge/                  # decision table, rename detection, conflict policy
│   │   ├── outbox/                 # durable intent log, retry/backoff classification
│   │   ├── filter/                 # .cloudallignore matcher, size/regex filters, sync modes
│   │   ├── hash/                   # streaming multi-hash, chunk records
│   │   ├── path/                   # rel-path normalization, platform case rules
│   │   └── journal/               # write-ahead file-op helpers (temp/fsync/rename)
│   ├── cloudall-providers/         # trait + 7 adapters, error taxonomy, retry metadata
│   │   ├── trait.rs                # CloudProvider, Capabilities, HashStrategy
│   │   ├── gdrive/
│   │   ├── onedrive/
│   │   ├── s3/
│   │   ├── sftp/
│   │   ├── smb/
│   │   ├── webdav/
│   │   └── ftp/
│   ├── cloudalld/                  # process entry, runtime, ipc server, keyring, watchers,
│   │   ├── config/                 # TOML load, validation, defaults, path resolution
│   │   ├── ipc/                    # framing, dispatch, push channel, protocol version
│   │   ├── engine/                 # pair supervisor, reconcile loop, transfer pool
│   │   ├── watch/                  # inotify/FSEvents/ReadDirectoryChangesW + debounce
│   │   ├── secrets/                # keyring wrapper, lock-state detection
│   │   ├── auth/                   # OAuth2 PKCE loopback, token refresh, device flows
│   │   ├── schedule/               # rate buckets, quiet hours, metered detection
│   │   └── diagnostics/            # logs ring buffer, redaction, export
│   ├── cloudall/                   # CLI: arg parsing, client, JSON output, hooks, exit codes
│   └── cloudall-gui/               # egui/eframe GUI: app state, IPC worker, views, tray
├── proto/
│   ├── rpc-v1.schema.json          # JSON Schema for every method/event
│   └── ipc-examples/               # golden request/response fixtures
├── tests/
│   ├── fixtures/                   # provider record/replay, sample trees
│   └── fault/                      # injector scenarios, crash points
└── docs/
    ├── cloudall_full_specification.md
    ├── TECHNICAL_DESIGN.md         # this document
    ├── PROVIDERS.md                # per-adapter runbooks
    └── OPERATIONS.md               # install, service units, troubleshooting
```

Dependency direction is strictly acyclic:

```text
cloudall (CLI) ─┐
gui (external) ─┼─► ipc schema ─► cloudalld ─► cloudall-providers ─► cloudall-core
```

`cloudall-core` has no `reqwest`, no keyring, no platform watcher crates. This keeps the merge
engine testable in-memory with no daemon and no network.

### 4.1 Candidate dependency stack

| Concern | Crate | Notes |
| :--- | :--- | :--- |
| Async runtime | `tokio` | multi-thread runtime, `sync`, `fs`, `net`, `time` |
| HTTP | `reqwest` (rustls) | rustls avoids OpenSSL ABI/version drift across distros |
| TLS | `rustls` + `webpki-roots` + OS trust store | custom CA import required by spec |
| Google Drive | hand-rolled REST client over `reqwest` | generated libraries lag API changes; surface is small |
| Microsoft Graph | hand-rolled REST client over `reqwest` | OAuth + delta + upload session endpoints only |
| S3 | `aws-sdk-s3` (or `rust-s3`) | SigV4, multipart, checksums; configure custom endpoint |
| SFTP | `russh` + `russh-sftp` | pure Rust, SSH agent delegation, `known_hosts` handling |
| SMB | `smb-rs` (or `smbclient` FFI) | SMB 2/3, signing, encryption negotiation |
| WebDAV | `reqwest` + `quick-xml` | PROPFIND multistatus parser, ETag handling |
| FTP | `suppaftp` (rustls) | explicit TLS default, MLSD |
| SQLite | `rusqlite` (bundled) | bundled avoids distro version skew; WAL |
| Secrets | `keyring` crate + platform-specific fallbacks | see §12.2 |
| Watchers | `notify` | backend selection per OS (`inotify`, `FSEvents`, `ReadDirectoryChangesW`) |
| Hashing | `sha2`, `md5`, `blake3` (internal), `quickxorhash` | single pass, parallel chunks |
| XML | `quick-xml` | WebDAV |
| Logging | `tracing`, `tracing-subscriber` | JSON + redacting filter layer |
| TOML | `toml` + `serde` | config |
| XML/JSON schemas | `serde_json`, `schemars` | IPC schema emission |

---

## 5. Configuration & Persistent State

### 5.1 Filesystem locations

| Purpose | Linux | macOS | Windows |
| :--- | :--- | :--- | :--- |
| Config | `$XDG_CONFIG_HOME/cloudall/config.toml` | `~/Library/Application Support/CloudAll/config.toml` | `%APPDATA%\CloudAll\config.toml` |
| Data root | `$XDG_DATA_HOME/cloudall/` | `~/Library/Application Support/CloudAll/` | `%LOCALAPPDATA%\CloudAll\` |
| Control DB | `<data>/state.db` | same | same |
| Pair DBs | `<data>/pairs/<pair-id>.db` | same | same |
| Runtime dir / socket | `$XDG_RUNTIME_DIR/cloudall/syncd.sock` (fallback `<data>/syncd.sock`) | `<data>/syncd.sock` (or `/tmp/cloudall-$UID/`) | `\\.\pipe\cloudall-syncd-<sid>` |
| Logs | `$XDG_STATE_HOME/cloudall/logs/` | `~/Library/Logs/CloudAll/` | `%LOCALAPPDATA%\CloudAll\logs\` |
| Staging (conflict materialization, resumable temp) | `<data>/staging/` | same | same |

Paths are resolved once at startup by `cloudalld::config::paths`, overridable for tests via
`CLOUDALL_HOME` (a single root that replaces config+data+state) and `CLOUDALL_SOCKET`.

### 5.2 `config.toml` (user-managed)

The config file holds **no secrets** — only keyring references. Accounts and pairs are declared
here so they are human-editable and diff-able; runtime status lives in SQLite.

```toml
[daemon]
log_level = "info"                 # trace|debug|info|warn|error
telemetry = false                  # local-only by default; opt-in
ipc_protocol = "1.0"
max_parallel_transfers = 4
poll_interval = "5m"               # for scan/poll backends, with ±20% jitter
debounce = "1500ms"
temp_suffix = ".cloudall-tmp"

[bandwidth]
global_upload = "0"                # 0 = unlimited, bytes/sec or human string
global_download = "0"
per_remote_upload = "0"
per_remote_download = "0"

[[schedules]]
name = "quiet-hours"
days = ["mon","tue","wed","thu","fri","sat","sun"]
start = "23:00"
end = "07:00"
action = "pause"                   # pause | limit
upload = "256KiB/s"
download = "512KiB/s"

[[remotes]]
id = "gd-personal"
kind = "gdrive"
display_name = "Google Drive — user@example.com"
secret_ref = "cloudall/remotes/gd-personal"     # keyring account key
account = "user@example.com"
options = { shared_drives = "all" }

[[remotes]]
id = "od-work"
kind = "onedrive"
display_name = "Microsoft 365 — work"
secret_ref = "cloudall/remotes/od-work"
tenant = "common"

[[pairs]]
id = "gd-docs"
remote = "gd-personal"
remote_root = "/CloudAll/Documents"   # provider-defined path root
local_root = "/home/user/Documents"
mode = "bidirectional"                # bidirectional | mirror_upload | mirror_download | one_way_archive
conflict_policy = "keep_both"         # keep_both | prefer_local | prefer_remote | manual_queue
ignore_file = ".cloudallignore"
mass_delete = { max_files = 100, max_bytes = "1GiB", action = "pause" }
```

### 5.3 Control-plane schema (`state.db`)

All timestamps are Unix milliseconds (UTC). IDs are ULID/UUIDv7 strings (sortable).

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;

-- Applied migration head. Daemon refuses to start if max(version) > supported.
CREATE TABLE schema_migrations (
    version     INTEGER PRIMARY KEY,
    applied_at  INTEGER NOT NULL
);

-- Remotes mirror [[remotes]] in config.toml; config is the source of truth,
-- this table caches validation results and runtime state.
CREATE TABLE remotes (
    id           TEXT PRIMARY KEY,
    kind         TEXT NOT NULL,            -- gdrive|onedrive|s3|sftp|smb|webdav|ftp
    display_name TEXT NOT NULL,
    account      TEXT,
    endpoint     TEXT,
    secret_ref   TEXT NOT NULL,
    options_json TEXT NOT NULL DEFAULT '{}',
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE TABLE pairs (
    id              TEXT PRIMARY KEY,
    remote_id       TEXT NOT NULL REFERENCES remotes(id) ON DELETE RESTRICT,
    remote_root     TEXT NOT NULL,
    local_root      TEXT NOT NULL,
    mode            TEXT NOT NULL,
    conflict_policy TEXT NOT NULL DEFAULT 'keep_both',
    ignore_file     TEXT NOT NULL DEFAULT '.cloudallignore',
    enabled         INTEGER NOT NULL DEFAULT 1,
    created_at      INTEGER NOT NULL
);

-- Runtime status, updated by the pair supervisor. Survives restart.
CREATE TABLE pair_status (
    pair_id            TEXT PRIMARY KEY REFERENCES pairs(id) ON DELETE CASCADE,
    state              TEXT NOT NULL,          -- idle|scanning|syncing|paused|auth_required|keyring_locked|error
    last_full_scan_at  INTEGER,
    last_sync_at       INTEGER,
    delta_cursor       TEXT,                   -- provider-specific opaque token
    error_class        TEXT,
    error_message      TEXT,
    updated_at         INTEGER NOT NULL
);

-- Durable intent outbox, shared across pairs.
CREATE TABLE outbox (
    id              TEXT PRIMARY KEY,
    pair_id         TEXT NOT NULL REFERENCES pairs(id) ON DELETE CASCADE,
    node_id         TEXT NOT NULL,
    op              TEXT NOT NULL,             -- upload|download|mkdir|move|delete_local|delete_remote
    payload_json    TEXT NOT NULL,
    state           TEXT NOT NULL DEFAULT 'queued', -- queued|inflight|done|failed|cancelled
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
CREATE INDEX outbox_due ON outbox(state, next_attempt_at);
CREATE INDEX outbox_pair ON outbox(pair_id, state);

-- Resumable transfer sessions (upload session ids, parts, temp paths).
CREATE TABLE transfers (
    id             TEXT PRIMARY KEY,           -- provider session id or local uuid
    pair_id        TEXT NOT NULL,
    outbox_id      TEXT NOT NULL REFERENCES outbox(id) ON DELETE CASCADE,
    direction      TEXT NOT NULL,              -- upload|download
    bytes_total    INTEGER NOT NULL,
    bytes_done     INTEGER NOT NULL DEFAULT 0,
    chunk_size     INTEGER NOT NULL,
    parts_json     TEXT NOT NULL DEFAULT '[]', -- [{index, etag, size, done}]
    remote_ref     TEXT,                       -- object key / upload URL / file id
    temp_path      TEXT,
    expires_at     INTEGER,
    state          TEXT NOT NULL,              -- open|completed|aborted
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);
CREATE INDEX transfers_outbox ON transfers(outbox_id);

-- Conflict Center queue.
CREATE TABLE conflicts (
    id             TEXT PRIMARY KEY,
    pair_id        TEXT NOT NULL REFERENCES pairs(id) ON DELETE CASCADE,
    node_id        TEXT NOT NULL,
    local_rel_path TEXT NOT NULL,
    kind           TEXT NOT NULL,               -- content|delete_modify|rename_collision|metadata
    base_hash      TEXT,
    local_hash     TEXT,
    remote_hash    TEXT,
    local_mtime    INTEGER,
    remote_rev     TEXT,
    conflict_path  TEXT,                        -- materialized conflict copy (local rel path)
    staging_path   TEXT,                        -- preserved copy for manual resolution
    state          TEXT NOT NULL DEFAULT 'open',-- open|resolved|dismissed
    resolution     TEXT,                        -- keep_local|keep_remote|keep_both
    created_at     INTEGER NOT NULL,
    resolved_at    INTEGER
);
CREATE INDEX conflicts_open ON conflicts(pair_id, state);

-- Undo journal for conflict actions (batch undo).
CREATE TABLE conflict_undo (
    id            TEXT PRIMARY KEY,
    conflict_id   TEXT NOT NULL REFERENCES conflicts(id) ON DELETE CASCADE,
    action        TEXT NOT NULL,
    pre_state     TEXT NOT NULL,               -- JSON snapshot before action
    post_state    TEXT NOT NULL,               -- JSON snapshot after action
    created_at    INTEGER NOT NULL,
    undone_at     INTEGER
);

-- Mass-delete guardrail holds.
CREATE TABLE delete_holds (
    id           TEXT PRIMARY KEY,
    pair_id      TEXT NOT NULL,
    planned      INTEGER NOT NULL,
    planned_bytes INTEGER NOT NULL,
    items_json   TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    state        TEXT NOT NULL DEFAULT 'pending', -- pending|approved|cancelled
    decided_at   INTEGER
);

-- Log store drained by `logs.tail` and the GUI Logs form.
CREATE TABLE events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ts          INTEGER NOT NULL,
    level       TEXT NOT NULL,
    category    TEXT NOT NULL,                 -- sync|transfer|auth|ipc|conflict|provider|system
    pair_id     TEXT,
    message     TEXT NOT NULL,
    fields_json TEXT NOT NULL DEFAULT '{}',
    redacted    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX events_ts ON events(ts DESC);
CREATE INDEX events_pair ON events(pair_id, ts DESC);
```

### 5.4 Pair base-state schema (`pairs/<pair-id>.db`)

One database per pair isolates WAL checkpoints, lock contention, and corruption blast radius.
The pair task is the only writer; SQLite still provides crash atomicity.

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA cache_size = -8000;            -- ~8 MB page cache
PRAGMA temp_store = MEMORY;

-- One row per tracked entity (file or directory), keyed by CloudAll node id.
CREATE TABLE nodes (
    id              TEXT PRIMARY KEY,          -- stable CloudAll node id (ULID)
    parent_id       TEXT,                      -- node id of parent dir, NULL for root
    kind            TEXT NOT NULL,             -- file|dir
    local_rel_path  TEXT NOT NULL,             -- normalized, forward slashes, no root
    remote_id       TEXT,                      -- provider object id (files/dirs)
    remote_parent_id TEXT,
    remote_rev      TEXT,                      -- rev/etag/version for change detection
    size            INTEGER NOT NULL DEFAULT 0,
    content_hash    TEXT,                      -- "sha256:<hex>" canonical
    provider_hash   TEXT,                      -- provider-native (md5/quickxor/etag)
    local_mtime     INTEGER,                   -- ns precision
    local_ctime     INTEGER,
    local_inode     INTEGER,                   -- inode / file_id / volume+index
    remote_mtime    INTEGER,
    sync_state      TEXT NOT NULL,             -- see §6.1
    deleted         INTEGER NOT NULL DEFAULT 0,-- tombstone flag
    conflict_id     TEXT,
    error           TEXT,
    last_seen_local INTEGER,                   -- scan generation that last observed it
    last_seen_remote INTEGER,
    UNIQUE(local_rel_path)
);
CREATE INDEX nodes_remote_id ON nodes(remote_id);
CREATE INDEX nodes_parent ON nodes(parent_id);
CREATE INDEX nodes_hash ON nodes(content_hash);
CREATE INDEX nodes_state ON nodes(sync_state);
CREATE INDEX nodes_tombstone ON nodes(deleted, sync_state);

-- Chunk digests for resume, integrity, and later dedupe.
CREATE TABLE chunks (
    node_id      TEXT NOT NULL,
    idx          INTEGER NOT NULL,
    size         INTEGER NOT NULL,
    sha256       TEXT NOT NULL,
    part_etag    TEXT,                         -- provider part tag after upload
    uploaded     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (node_id, idx)
);

-- Per-run scan bookkeeping (generation counter used by last_seen_*).
CREATE TABLE scans (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    kind        TEXT NOT NULL,                 -- local_full|remote_full|remote_delta
    started_at  INTEGER NOT NULL,
    finished_at INTEGER,
    generation  INTEGER NOT NULL,
    cursor_in   TEXT,
    cursor_out  TEXT,
    entries     INTEGER NOT NULL DEFAULT 0,
    errors      INTEGER NOT NULL DEFAULT 0
);

-- Tombstones that can no longer be resurrected; retained for delete-propagation.
CREATE TABLE tombstones (
    node_id      TEXT PRIMARY KEY,
    deleted_at   INTEGER NOT NULL,
    origin       TEXT NOT NULL,                -- local|remote
    local_rel_path TEXT,
    remote_id    TEXT
);

-- Rename detection candidates (content hash → node ids) for the live pass.
CREATE INDEX nodes_lookup ON nodes(content_hash, size) WHERE content_hash IS NOT NULL;
```

### 5.5 Base-state advance invariants

These are the rules that make the engine crash-safe. They are asserted in code and covered by
fault-injection tests:

1. **Intent before effect.** An outbox row (or a row in the pair DB's staging table for moves)
   is committed and `fsync`'d before any remote or local side effect begins.
2. **Base advances only after verification.** A node's `content_hash`, `remote_rev`,
   `local_mtime`, and `local_inode` are updated in the same transaction that marks the
   outbox item `done`, and only after the transferred bytes were hashed and matched.
3. **No partial visibility.** Downloads are written to `<staging>/<uuid>.part`, `fsync`'d,
   hashed, then atomically `rename`d (or `MoveFileEx` / `ReplaceFile` on Windows) into place.
   A `sync_state` transition to `synced` happens only after the rename succeeds.
4. **Delete is a tombstone, not a row removal.** Rows move to `tombstones` so a delete sweeping
   past a concurrent edit is detected as a delete/modify conflict instead of a resurrection.
5. **Generation-based absence.** `last_seen_local`/`last_seen_remote` record the scan generation.
   "Absent" is a conclusion drawn only after a completed full scan of the relevant side; a
   watched event or a delta page alone never proves absence.
6. **Idempotent outbox.** Re-executing a `done` or `failed` item after a crash is safe: uploads
   are keyed by (pair, node, content hash) and are overwritten rather than duplicated; deletes
   of already-gone objects are treated as success; moves check current parent first.

---

## 6. Sync Engine Design

### 6.1 Node state machine

```mermaid
stateDiagram-v2
    [*] --> new
    new --> synced: upload or download verified
    synced --> local_dirty: local event
    synced --> remote_dirty: remote delta
    local_dirty --> uploading: op dispatched
    remote_dirty --> downloading: op dispatched
    uploading --> synced: hash verified
    downloading --> synced: hash verified
    local_dirty --> both_dirty: remote delta arrives
    remote_dirty --> both_dirty: local event arrives
    both_dirty --> conflict: both diverged from base
    both_dirty --> synced: converged (equal content)
    conflict --> synced: resolved
    synced --> pending_delete_local: remote deleted
    synced --> pending_delete_remote: local deleted
    pending_delete_local --> deleted: local trash ok
    pending_delete_remote --> deleted: remote trash ok
    uploading --> local_dirty: transient failure (backoff)
    downloading --> remote_dirty: transient failure (backoff)
    synced --> error: permanent failure
    error --> synced: user action / retry
    deleted --> [*]
```

Transitions are computed by the reconciler and applied inside the pair-DB transaction that
completes the corresponding outbox item. `sync_state` is a persisted projection; the source of
truth for "what is pending" is the outbox.

### 6.2 Reconciliation cycle

A pair runs one cycle at a time, triggered by (a) debounced local watcher events, (b) the
remote poll timer, (c) IPC `sync.now`, (d) startup, (e) backoff expiry. A cycle proceeds:

```text
reconcile(pair):
  1. if paused / auth_required / keyring_locked: return
  2. snapshot basis:
       local  := local_watcher_events ++ (full_scan if scan_due)
       remote := delta_since(cursor) or scan_remote(root) if scan_due
  3. for each candidate entity (path or remote id):
       row := pair_db.nodes[path or remote_id]      (one indexed read)
       classify(row, local_obs, remote_obs)          -> Decision (see §6.4)
  4. rename pass: pair up delete/create candidates with equal content_hash
       or equal inode/remote_id; rewrite as move ops before decision table
  5. guardrail pass: if delete ops count/bytes exceed threshold -> hold + emit
       event, do not dispatch deletes
  6. conflict pass: decisions marked conflict -> materialize staging copies,
       insert conflicts rows, emit conflict.detected
  7. write intents: one transaction inserts all outbox rows for the cycle
  8. dispatch to transfer pool (bounded); on each completion, pair task applies
       base-state advance + emits item.synced / progress.tick
  9. persist cursor + scan generation, update pair_status, emit status.get state
```

Cycles are **stateless between runs** except for the pair DB; this is what permits safe restarts
mid-cycle. If the daemon dies between step 7 and step 8, the next boot resumes the outbox.

### 6.3 Change detection

**Local side.** `notify` watcher on the pair's `local_root`:

- events are coalesced per path in a 1.5 s debounce window (configurable);
- write/close-write triggers a stat + hash deferral (hash is computed only when a transfer is
  needed, or eagerly if the file is small and likely to be uploaded);
- rename events are correlated with sibling create/remove events within the debounce window;
- a full local sweep runs at startup and on a configurable drift interval (default 6 h) to
  catch missed events (network filesystems, watcher overflow, suspended laptop).

**Remote side, delta-capable (Google Drive, OneDrive):**

- `changes.list` / `/drive/root/delta` with persisted `delta_cursor`;
- the cursor is persisted only after the resulting intents are committed, so a crash replays
  the same delta harmlessly (idempotent by node identity);
- `410 Gone` / `resyncRequired` → discard cursor, schedule a full remote scan, and mark absent
  nodes only after that scan completes.

**Remote side, scan/poll (S3, SFTP, SMB, WebDAV, FTP):**

- paged listing with bounded concurrency (default 4 metadata requests in flight);
- entries are compared to base state by (remote id/key + rev/etag + size + mtime);
- `mtime` alone is never trusted for change detection on FTP/SMB (minute/second truncation,
  clock skew); size + mtime within tolerance flags a re-hash, which is authoritative;
- poll interval default 5 min with ±20 % jitter, per-remote overridable; a scan pass is skipped
  when the previous one has not finished (no pile-up).

### 6.4 Merge decision table

Inputs: base row (`B`: present/absent, `hash_b`, `remote_rev_b`), local observation (`L`:
present/absent, `hash_l`), remote observation (`R`: present/absent, `hash_r`, `rev_r`).

| B | L | R | Condition | Decision |
| :--- | :--- | :--- | :--- | :--- |
| absent | present | absent | — | `upload_new` |
| absent | absent | present | — | `download_new` |
| absent | present | present | `hash_l == hash_r` | `adopt` (no transfer) |
| absent | present | present | differs | `conflict(kind=content)` |
| present | present | present | `hash_l == hash_b`, `rev_r == rev_b` | `noop` |
| present | present | present | `hash_l != hash_b`, `rev_r == rev_b` | `upload_update` |
| present | present | present | `hash_l == hash_b`, `rev_r != rev_b` | `download_update` |
| present | present | present | `hash_l != hash_b`, `rev_r != rev_b`, `hash_l == hash_r` | `converge` (advance base) |
| present | present | present | `hash_l != hash_b`, `rev_r != rev_b`, `hash_l != hash_r` | `conflict(kind=content)` |
| present | absent | present | `rev_r == rev_b` | `delete_remote` (trash) |
| present | absent | present | `rev_r != rev_b` | `conflict(kind=delete_modify)`, favor remote, restore local as conflict copy |
| present | present | absent | `hash_l == hash_b` | `delete_local` (to `.cloudall-trash`) |
| present | present | absent | `hash_l != hash_b` | `conflict(kind=delete_modify)`, favor local, re-upload as conflict copy |
| present | absent | absent | — | `drop_base` (tombstone both) |
| absent | absent | absent | — | `remove_row` |

Sync modes modify the table:

- `mirror_upload`: `R` changes are ignored; `delete_local`/`conflict` on remote side suppressed;
  local delete still propagates.
- `mirror_download`: mirror image; local edits are overwritten (after a safety conflict copy
  unless configured otherwise).
- `one_way_archive`: `download_update` and `delete_remote` are suppressed; local edits create
  new versioned remote names (`file.2026-12-30T121500Z.ext`) if the provider has no versioning.

### 6.5 Rename and move detection

Rename detection is a **pre-pass** that rewrites delete+create pairs into move ops so large
trees are not re-transferred.

**Remote-originated renames.** Providers with stable object identity and parent pointers
(GDrive, OneDrive, WebDAV with ETags, SFTP inode when returned, SMB) report a changed parent or
name while `remote_id` is unchanged → `move` op directly (no table lookup needed). For S3/FTP
there is no identity: match by `content_hash` + `size` among remote-delete candidates and
remote-create candidates, disambiguated by nearest common ancestor and by mtime ordering.

**Local-originated renames.**

1. Within one debounce window, collect removed paths `D` and added paths `A`.
2. `inode` equality (`(local_inode, volume_id)`) is a strong signal; if matched, require
   `size` equality and, for files > 1 MiB, mark for hash verification before dispatching.
3. Fallback: hash equality with unique match (`count(D_hash) == 1 && count(A_hash) == 1`).
4. Ambiguous (multiple matches): do not guess — treat as delete + upload/download.
5. Emit `move` ops with payload `{ node_id, from_path, to_path, remote_from, remote_to }`.

**Directory moves.** A renamed directory emits a single `move` of the directory node; children
are re-pathed locally by prefix rewrite in one transaction, and on delta-capable providers the
new parent pointer makes the subtree move server-side. On scan-only providers, child renames are
derived from the parent move and matched by hash recursively; unresolved children fall back to
move-by-recreate.

### 6.6 Conflict handling

**Materialization.** When a decision is `conflict`:

1. The remote version becomes the canonical node content (base advances to remote after
   download), and the local divergent version is preserved as a conflict copy:
   `<stem> (conflict YYYY-MM-DD - <host>).<ext>` in the same directory. Collisions append
   `-2`, `-3`, …. The hostname is sanitized per provider rules (see §7.6).
2. The conflict copy is inserted as a new node with `sync_state = new` so it syncs both sides
   as an ordinary file — the user can delete or merge it whenever they like.
3. With `conflict_policy = manual_queue`, the local version is instead moved to
   `<data>/staging/<conflict-id>/<rel-path>` and the `conflicts` row records `staging_path`. The
   canonical local file is updated to the remote version; nothing is uploaded until resolution.
   This is the only path that can overwrite the local file, and only after the staging copy is
   fsync'd.

**Resolution actions** (IPC `conflict.resolve`):

| Action | Effect | Undo journal records |
| :--- | :--- | :--- |
| `keep_local` | upload local content over remote; base advances; conflict copy removed | prior hashes, remote_rev, conflict row state |
| `keep_remote` | download remote over local (atomic commit); conflict copy removed | prior local hash, mtime, conflict row state |
| `keep_both` | accept the conflict copy as permanent; clear the conflict row | conflict row state, new node id |
| `dismiss` | mark resolved without content change (conflict copy stays) | conflict row state |

`conflict.undo` reverses the last action within the journal; batch undo applies in reverse
order. Undo restores base hashes and re-enqueues the corresponding transfer if needed.

### 6.7 Transfer pipeline

**Download**

```text
resolve target <- staging/<uuid>.part
open with O_CREAT|O_EXCL; write stream, hash chunks on the fly
resume (if Range supported): stat(.part), GET with Range: bytes=<n>-
on completion:
    fsync(file); compare size and provider hash/sha256 against expected
    if mismatch: discard .part, mark transient, retry
    atomic rename(<part>, <final>)          (Windows: ReplaceFile / MoveFileEx)
    fsync(parent dir)                        (POSIX best-effort)
    transaction: nodes.state = synced, mtime/inode/hash persisted, outbox.done
```

**Upload**

```text
small (<= multipart_threshold, default 8 MiB):
    stream file once, multi-hash (sha256, md5/quickxor as needed)
    PUT directly to final key/name; for atomic-rename providers upload temp name then rename
    verify provider-returned hash/etag when available; persist version/rev
large:
    init resumable session (provider-specific), persist transfers row (session id, chunk size)
    parts: 4 workers, each reads a 4 MiB chunk, uploads, records part_etag in transfers.parts_json
    resume: on restart, list provider parts (or trust stored etags) and skip completed indices
    complete; verify; persist node rev; delete session row on success
```

Failure classification drives retry:

| Class | Examples | Policy |
| :--- | :--- | :--- |
| `Transient` | 5xx, connection reset, timeout, SFTP EOF | exponential backoff (1 s → 5 m, jitter), `attempts` persisted |
| `RateLimited` | 429, `Retry-After`, Graph throttling | honor `Retry-After` exactly, then jittered bucket |
| `AuthRequired` | 401, refresh token revoked, expired SSH key | emit `auth.required`, pause remote, state `auth_required` |
| `Forbidden` | 403 policy, SMB access denied, quota exceeded | terminal; surface `error` with actionable message |
| `NotFound` | object gone mid-transfer | re-stat; reconcile as remote delete |
| `Conflict` | remote rev changed mid-upload (`If-Match` mismatch) | re-run decision table for that node |
| `Local` | disk full, permission denied, file vanished | terminal; emit `error`, allow retry |

### 6.8 Delete pipeline & guardrails

- Provider trash first: GDrive `trash`, OneDrive recycle bin, WebDAV `MOVE` to trash collection
  where available, SMB server recycle bin if configured. S3/SFTP/FTP have no trash: move to a
  `.cloudall-trash/<YYYY-MM-DD>/` prefix/key under the pair root, retained 30 days by default.
- Local deletes go to OS trash when supported (freedesktop trash spec, macOS `~/.Trash`, Windows
  Recycle Bin via `SHFileOperation`/`IFileOperation`) behind the same abstraction; otherwise
  move to `.cloudall-trash` inside the pair root.
- **Mass-delete guardrail.** Before dispatching a batch of deletes, count and sum sizes. If
  either exceeds `mass_delete` thresholds, insert a `delete_holds` row, emit a
  `conflict.detected`-adjacent event (and `status` change), and dispatch nothing until
  `delete.approve` / `delete.cancel` arrives. The default thresholds (100 files / 1 GiB, action
  `pause`) are deliberately low; the guardrail exists to stop a bad mount or a local folder
  that vanished from wiping the cloud.
- A local root that is **missing or unreadable at cycle time** is treated as an error, never as
  "all files deleted" (protection against unplugged drives and unmounted shares).

### 6.9 Ignore rules, filters, and sync modes

`.cloudallignore` at the local root (and optionally nested) uses gitignore-style globs:
`!` negation, trailing `/` directory-only, `**` recursive, comments `#`. Semantics:

| Rule | Behavior |
| :--- | :--- |
| Pattern match on a file | Untracked. Existing base row for it becomes `ignored`; it is not deleted on either side. |
| Pattern match on a directory | Subtree untracked; removal of a previously tracked file is a local-only delete, not a remote delete. |
| Negation re-includes | Only for paths not already tracked by an ancestor pattern. |
| `.cloudallignore` itself | Always synced (it is not ignored). |
| `CLOUDALL_IGNORE_OVERRIDES` env | Precedence above file rules for tests/ops. |

Built-in baseline ignores (overridable): `.cloudall-tmp*`, `.cloudall-trash/`, `.git/` (opt-in
sync via explicit negation), `Thumbs.db`, `.DS_Store`, `desktop.ini`, `~$*`.

Filters also include global max file size (default unlimited, `0`), regex excludes, and
per-pair `mode` (see §6.4). The matcher is compiled to a single ordered rule list per pair and
cached; re-parsed when the ignore file's mtime changes, which also triggers a full local sweep.

---

## 7. Provider Abstraction

### 7.1 Trait

```rust
#[async_trait]
pub trait CloudProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn capabilities(&self) -> Capabilities;
    fn hash_strategy(&self) -> HashStrategy;

    /// Connectivity, quota, and root identity. Called at startup and after auth.
    async fn probe(&self) -> Result<RemoteInfo, ProviderError>;

    /// Delta-capable providers. Returns a page and the cursor to continue from.
    async fn delta(
        &self,
        cursor: Option<&Cursor>,
        page: PageRequest,
    ) -> Result<DeltaPage, ProviderError>;

    /// Scan/poll providers (and full resync for delta providers).
    /// Calls `sink` per entry; returns a continuation handle for paging.
    async fn scan(
        &self,
        root: &RemotePath,
        opts: ScanOptions,
        sink: &mut (dyn FnMut(RemoteEntry) + Send),
    ) -> Result<ScanOutcome, ProviderError>;

    async fn stat(&self, id: &RemoteId) -> Result<RemoteEntry, ProviderError>;

    async fn create_dir(
        &self,
        parent: &RemoteId,
        name: &str,
    ) -> Result<RemoteEntry, ProviderError>;

    /// Single-shot upload (small files and all providers; multipart falls back here).
    async fn upload(&self, req: UploadRequest<'_>) -> Result<RemoteEntry, ProviderError>;

    /// Multipart / resumable lifecycle; `capabilities().resumable_upload` gates use.
    async fn begin_upload(&self, req: UploadInit<'_>) -> Result<UploadSession, ProviderError>;
    async fn put_part(&self, s: &UploadSession, idx: u32, bytes: Bytes) -> Result<PartTag, ProviderError>;
    async fn finish_upload(
        &self,
        s: &UploadSession,
        parts: &[PartTag],
    ) -> Result<RemoteEntry, ProviderError>;
    async fn abort_upload(&self, s: &UploadSession) -> Result<(), ProviderError>;

    async fn download(&self, req: DownloadRequest) -> Result<DownloadStream, ProviderError>;

    async fn rename(
        &self,
        id: &RemoteId,
        new_parent: &RemoteId,
        new_name: &str,
    ) -> Result<RemoteEntry, ProviderError>;

    /// Trash first when supported; otherwise delete (pair engine handles archive).
    async fn delete(&self, id: &RemoteId, policy: DeletePolicy) -> Result<(), ProviderError>;

    async fn quota(&self) -> Result<Quota, ProviderError>;
}

pub struct Capabilities {
    pub delta_feed: bool,
    pub atomic_rename: bool,
    pub resumable_upload: bool,
    pub range_download: bool,
    pub server_side_move: bool,
    pub trash: bool,
    pub case_sensitive: bool,
    pub max_path_len: Option<u32>,
    pub forbidden_chars: &'static str,
    pub supports_if_match: bool,
    pub supports_locking: bool,
}

pub enum HashStrategy {
    Sha256,
    Md5,               // Google Drive
    QuickXor,          // OneDrive / M365
    EtagOnly,          // S3, WebDAV (opaque)
    MtimeSizeOnly,     // FTP, some SMB servers
}
```

### 7.2 Adapter matrix

| Adapter | Auth | Change feed | Resumable | Atomic rename | Hash | Trash | Quirks to encode |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **gdrive** | OAuth2 PKCE, `drive` scope (+ `drive.file` opt-in) | `changes.list` (pageToken) | 308 resumable sessions | yes (`files.update` move) | MD5 (binary), `md5Checksum`; Google Docs have none | yes | duplicate names allowed (identity is id only); shared drives need `supportsAllDrives` + `includeItemsFromAllDrives`; Docs/Sheets/Slides → export rules or skip; 403/429 backoff |
| **onedrive** | OAuth2 PKCE, Graph `Files.ReadWrite.All` (or delegated) | `/drive/root/delta` | upload sessions (`nextExpectedRanges`) | yes (`PATCH` parentReference+name) | QuickXorHash (+ SHA-256 for some) | yes | forbidden chars `" * : < > ? / \` and pipe; path length ~400 chars; `Retry-After`; SharePoint needs site library drive id; conflict behavior on same-name create |
| **s3** | SigV4, static or role credentials | none (prefix listing) | multipart (min part 5 MiB except last, max 10k) | no (copy+delete) | ETag (MD5 only for single-part; multipart ETag is not MD5) | no (`.cloudall-trash` prefix) | directory markers vs prefixes; `x-amz-copy-source` URL-encoding; retry 503 `SlowDown`; checksum headers; region/custom endpoint |
| **sftp** | SSH key / agent / password; host-key pinning | none | offset resume (append/REST-like) | yes (`posix-rename@openssh.com`) | none (size+mtime, or remote `sha256sum` probe option) | no | `known_hosts` TOFU + pin; perms/ownership preservation best-effort; missing POSIX rename → temp+rename; symlinks skipped |
| **smb** | NTLM/Kerberos/guest policy; SMB 3.x signing/encryption | none (lease/oplock hints only) | no (ranged write) | yes (rename within share) | none | server-dependent | case-insensitive by default → case-collision handling; byte-range locks; `\\server\share` path mapping; SMBv1 disabled |
| **webdav** | Basic (secret in keyring) / bearer / client cert | none (`PROPFIND` + ETag) | no (or ranged PUT) | yes (`MOVE`) | ETag (may be weak or mtime-derived) | `MOVE` to trash collection if available | multistatus XML namespaces; `If-Match` conditional writes; Nextcloud/ownCloud quirks; TLS verification + custom CA |
| **ftp** | user/pass; **explicit TLS default** | none (`MLSD` / `LIST`) | `REST` (limited) | yes (`RNFR`/`RNTO`) | none | no | warn on plaintext FTP; passive mode; `OPTS UTF8 ON`; mtime minute-granularity → size+mtime tolerance; `MLSD` fallback to `LIST` parsing |

### 7.3 Error taxonomy

`ProviderError` is a small enum with `class: ErrorClass`, `retry_after: Option<Duration>`,
`human: String`, `source`. The engine maps `class` to the retry table in §6.7; adapters never
sleep or retry internally except for transport-level connection establishment (one retry).
All provider requests flow through a shared `Http/MetadataClient` that enforces the rate bucket,
jitter, and per-host connection cap.

### 7.4 Duplicate-name and identity handling

Providers that allow duplicate names (GDrive) or whose path alone is ambiguous (S3 prefixes,
FTP) are tracked by remote id/key, never by path. The base-state `nodes` row is the join between
`local_rel_path` and `remote_id`. When a provider has no stable id (S3, FTP), the remote id is
the full key/path and identity after a rename is established by the rename pass (§6.5).

### 7.5 Path normalization & platform rules

- Internally: relative paths, forward slashes, UTF-8, NFC-normalized on macOS.
- Windows/macOS local filesystems are case-insensitive: a case-only rename on the remote is
  applied as a two-step local rename through a temp name; case collisions on a case-sensitive
  remote are resolved by keeping both and flagging a conflict if they map to one local name.
- Provider constraints (`forbidden_chars`, `max_path_len`) are validated before dispatch; a
  violation is a terminal `error` on the node with a clear message, never a silent rename.
- Path length accounting includes the remote root prefix for providers that enforce limits on
  the full path.

### 7.6 Hostname sanitization for conflict copies

The conflict-copy hostname is truncated to 32 chars, stripped of provider-forbidden characters
and control characters, and falls back to `host` if empty. The final basename is validated
against `capabilities().max_path_len`; if it would exceed the limit, the stem is truncated (not
the extension).

---

## 8. IPC Contract

> **Implementation note:** the daemon now exposes a local HTTP **REST API**
> (`axum`) instead of JSON-RPC over a socket. See
> [`docs/DAEMON_REST_API.md`](DAEMON_REST_API.md) for the implemented endpoints.
> The JSON-RPC design below is kept as historical reference for method shapes
> and semantics.

### 8.1 Transport and framing

| Platform | Listener | Permissions | Peer verification |
| :--- | :--- | :--- | :--- |
| Linux | Unix socket `$XDG_RUNTIME_DIR/cloudall/syncd.sock` (fallback `<data>/syncd.sock`) | `0600`, dir `0700` | `SO_PEERCRED` uid == daemon uid |
| macOS | Unix socket in `<data>/syncd.sock` (or `/tmp/cloudall-$UID/`) | `0600` | `LOCAL_PEERCRED` uid check |
| Windows | Named pipe `\\.\pipe\cloudall-syncd-<sid>` | default DACL, `PIPE_REJECT_REMOTE_CLIENTS` | pipe client SID == daemon SID |

- **Framing:** one JSON object per line (NDJSON), UTF-8, terminated with `\n`. Maximum frame
  1 MiB; oversized or non-JSON frames close the connection with an error log.
- **Parallelism:** multiple concurrent requests per connection are allowed; responses carry the
  matching `id`. Notifications carry no `id`.
- **Backpressure:** per-connection outbound queue cap 256 messages. `progress.tick` is
  drop-oldest (it is superseded by the next tick); all other events and all responses are
  never dropped. A client that stops reading is disconnected after 10 s of blocked writes.

### 8.2 Handshake and versioning

First request **must** be `initialize`; any other method returns `1000 not_initialized`.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{
  "protocol_version":"1.0",
  "client":{"name":"CloudAll-GUI","version":"1.0.0","platform":"linux-x86_64"}
}}
```

```json
{"jsonrpc":"2.0","id":1,"result":{
  "protocol_version":"1.0",
  "daemon":{"version":"1.0.0","pid":4812,"started_at":1798700000000},
  "capabilities":["conflicts","schedules","delete_holds","logs","batch"],
  "limits":{"max_frame_bytes":1048576,"progress_hz":10}
}}
```

- Major mismatch → error `1000 incompatible_protocol` and the connection closes. Minor
  differences are additive: unknown fields are ignored, unknown methods return
  `1201 method_not_found`, unknown events are ignored by clients.
- The full method/event schema is generated into `proto/rpc-v1.schema.json` at build time and
  checked in; a CI job fails if the checked-in schema differs from the generated one.

### 8.3 Commands (client → daemon)

| Method | Params | Result | Notes |
| :--- | :--- | :--- | :--- |
| `auth.start` | `{remote_id, interactive?, flow?}` | `{flow_id, auth_url, expires_at}` | Starts OAuth PKCE loopback or key/credential prompt flow |
| `auth.cancel` | `{flow_id}` | `{}` | Aborts an in-progress flow and closes the listener |
| `remote.add` | `{kind, display_name, endpoint?, account?, options?, secret?}` | `{remote_id}` | Writes config + stores secret in keyring; `secret` is write-only and never echoed |
| `remote.remove` | `{remote_id, purge_state?}` | `{}` | Refuses if pairs reference it unless `force` |
| `remote.validate` | `{remote_id}` | `{ok, root_id, quota?}` | Calls `probe()` |
| `pair.add` | `{remote_id, remote_root, local_root, mode, conflict_policy?, ignore_file?, mass_delete?}` | `{pair_id}` | Validates local root exists and is writable |
| `pair.remove` | `{pair_id, delete_local?}` | `{}` | `delete_local` defaults false |
| `sync.pause` | `{scope: "all"\|"pair"\|"remote", id?, duration_s?}` | `{}` | Duration omitted = until resume |
| `sync.resume` | `{scope, id?}` | `{}` | |
| `sync.now` | `{pair_id?}` | `{cycle_id}` | Schedules an immediate reconciliation cycle |
| `conflict.resolve` | `{conflict_id, action: "keep_local"\|"keep_remote"\|"keep_both"\|"dismiss", batch?}` | `{resolved: n}` | `batch` applies the same action to all open conflicts of that pair |
| `conflict.undo` | `{conflict_id?}` | `{undone: n}` | Omitted id = undo most recent action |
| `delete.approve` | `{hold_id}` | `{dispatched: n}` | Releases a mass-delete hold |
| `delete.cancel` | `{hold_id}` | `{}` | Drops the held delete plan |
| `config.set` | `{patch: {...}}` | `{applied: [...]}` | Validated; rejected atomically on any invalid key |
| `logs.export` | `{path?, redact?: true}` | `{path, bytes, redacted}` | `redact` defaults true; writes to staging if path omitted |
| `shutdown` | `{graceful?: true}` | `{}` | Graceful: cancels at checkpoints, flushes DB, exits |

### 8.4 Queries (client → daemon)

| Method | Params | Result (shape) |
| :--- | :--- | :--- |
| `status.get` | `{pair_id?}` | `{daemon, keyring, overall_state, pairs: [{pair_id, state, pending_ops, bytes_pending, conflicts_open, last_sync_at, last_error}], totals: {up_bps, down_bps, active_transfers}}` |
| `remotes.list` | `{}` | `[{remote_id, kind, display_name, account, connected, quota, last_error}]` |
| `pairs.list` | `{}` | `[{pair_id, remote_id, remote_root, local_root, mode, enabled, status}]` |
| `conflicts.list` | `{pair_id?, state?, limit?, cursor?}` | `{items: [{id, pair_id, local_rel_path, kind, created_at, local_mtime, remote_rev}], next_cursor}` |
| `conflicts.get` | `{conflict_id}` | full conflict record incl. `staging_path`, hashes, sizes, diff hint |
| `transfers.list` | `{state?, pair_id?}` | `[{id, pair_id, direction, rel_path, bytes_done, bytes_total, state, attempts}]` |
| `logs.tail` | `{limit?, level?, category?, pair_id?, since_id?}` | `{items: [{id, ts, level, category, pair_id, message, fields}]}` |
| `quota.get` | `{remote_id}` | `{used, total, free, provider}` |
| `config.get` | `{section?}` | effective config (secrets omitted) |

### 8.5 Push events (daemon → client, JSON-RPC notifications)

| Method | Params | Frequency / Policy |
| :--- | :--- | :--- |
| `progress.tick` | `{seq, transfer_id, pair_id, direction, bytes_done, bytes_total, rate_bps, eta_s}` | ≤ 10 Hz per transfer, aggregated; drop-oldest |
| `item.synced` | `{seq, pair_id, node_id, rel_path, op, direction, size, hash}` | one per completed outbox item |
| `conflict.detected` | `{seq, conflict_id, pair_id, rel_path, kind}` | one per conflict created |
| `auth.required` | `{seq, remote_id, kind, reason, reauthable, auth_url?}` | on 401/refresh failure/keyring locked-auth |
| `rate_limited` | `{seq, remote_id, retry_after_ms, until}` | on 429 / provider throttle, at most once per window |
| `delete.hold` | `{seq, hold_id, pair_id, planned_files, planned_bytes}` | when guardrail trips |
| `status.changed` | `{seq, pair_id?, state, reason?}` | on pair/daemon state transitions |
| `keyring.state` | `{seq, state: "unlocked"\|"locked"\|"unavailable"}` | on change; GUI shows prompt |

The monotonic `seq` lets clients drop stale ticks on reconnect; after any reconnect the client
re-reads state via `status.get`, `conflicts.list`, and `transfers.list`.

### 8.6 Error codes

| Code | Name | Meaning |
| :--- | :--- | :--- |
| `-32700` | `parse_error` | Malformed JSON |
| `-32600` | `invalid_request` | Missing/incorrect JSON-RPC fields |
| `-32601` | `method_not_found` | Unknown method |
| `-32602` | `invalid_params` | Schema validation failed (includes JSON pointer) |
| `-32603` | `internal_error` | Unexpected daemon fault |
| `1000` | `not_initialized` | First request was not `initialize` |
| `1001` | `incompatible_protocol` | Major version mismatch |
| `1002` | `auth_required` | Remote needs (re)authentication |
| `1003` | `keyring_locked` | Secret store locked / unavailable |
| `1004` | `not_found` | Unknown pair/conflict/remote/transfer id |
| `1005` | `conflict_state` | Action invalid for current conflict state |
| `1006` | `busy` | Operation already in progress (e.g., cycle running for `pair.remove` purge) |
| `1007` | `permission_denied` | Local filesystem permission or policy refusal |
| `1008` | `provider_error` | Provider rejected the request; `data.class` carries the retry class |
| `1009` | `quota_exceeded` | Remote quota exhausted |
| `1010` | `validation_failed` | Config/pair validation error; `data.field` names the key |

---

## 9. CLI Design (`cloudall`)

Mirrors IPC with ergonomic verbs. Talks only to the daemon socket; never touches the database
directly (except `cloudall doctor --offline` for diagnostics when the daemon is down).

```text
cloudall status [--json] [--pair ID] [--watch]
cloudall auth login <remote-id> [--no-browser]          # prints URL, waits for loopback callback
cloudall auth logout <remote-id>
cloudall remote add gdrive --name "My Drive" [--account EMAIL]
cloudall remote add s3 --name backups --endpoint https://minio.lan --bucket cloudall
cloudall remote add sftp --name nas --host nas.lan --user user --key ~/.ssh/id_ed25519
cloudall remote add onedrive --name M365
cloudall remote add smb --name fileserver --share '\\nas\home'
cloudall remote add webdav --name nextcloud --url https://cloud.example/remote.php/dav
cloudall remote add ftps --name legacy --host ftp.example --user u   # FTPS default
cloudall remote list
cloudall remote validate <remote-id>
cloudall pair add <remote-id> --remote-root /CloudAll --local ~/CloudAll [--mode bidirectional]
cloudall pair list
cloudall pair remove <pair-id> [--delete-local]
cloudall sync [now] [--pair ID]
cloudall sync pause [--all | --pair ID | --remote ID] [--for 1h|24h]
cloudall sync resume [--all | --pair ID]
cloudall conflicts list [--pair ID] [--state open] [--json]
cloudall conflicts resolve <conflict-id> --keep local|remote|both
cloudall conflicts resolve --all --pair ID --keep remote
cloudall conflicts undo [<conflict-id>]
cloudall logs tail [-n 50] [--level warn] [--category auth] [--json]
cloudall logs export --redact -o cloudall-logs.zip
cloudall config get|set <key> <value>
cloudall delete approve|cancel <hold-id>
cloudall doctor [--offline]
cloudall daemon start|stop|restart|status       # wraps service manager, or spawns directly
```

**Exit codes:**

| Code | Meaning |
| :--- | :--- |
| 0 | Success |
| 1 | Generic failure / operation reported an error |
| 2 | Usage or argument error |
| 3 | Daemon not reachable |
| 4 | Authentication required |
| 5 | Open conflicts remain / operation blocked pending resolution |
| 6 | Mass-delete hold pending |
| 7 | Keyring locked |

**Output.** Human tables by default; `--json` emits one JSON document on stdout and diagnostics
on stderr. `--quiet` suppresses progress. Colors only when TTY and `NO_COLOR` unset.

**Hooks.** Configured in `config.toml`:

```toml
[[hooks]]
on = "post_sync"                 # pre_sync | post_sync | conflict_detected | auth_required
pair = "*"                      # or pair id
command = "/usr/local/bin/notify"
args = ["{pair_id}", "{synced_count}"]
timeout = "10s"
run_as = "user"                 # daemon uid; no shell by default
fail = "warn"                    # warn | abort (abort only valid for pre_sync)
```

Hooks receive structured env (`CLOUDALL_PAIR_ID`, `CLOUDALL_SYNCED`, `CLOUDALL_BYTES`), run
with a timeout, and are executed without a shell unless `shell = true` is set. Hook failures
never corrupt state; `pre_sync` with `fail = "abort"` skips the cycle and records the reason.

---

## 10. GUI Architecture (Rust / egui / eframe)

The desktop GUI is a Rust crate (`crates/cloudall-gui`) built on `egui`/`eframe` and
rendered natively (no browser engine). It remains a thin client: all networking and state
live in `cloudalld`, and the GUI can exit at any time without interrupting syncing.

### 10.1 Threading and update model

```mermaid
sequenceDiagram
    participant U as egui main thread
    participant W as IPC worker thread
    participant D as cloudalld
    U->>W: start with socket path / pipe name
    W->>D: connect + initialize + status.get
    loop read NDJSON frames
        D-->>W: push event or response
        W->>W: parse, validate, coalesce into shared state
        W->>U: shared snapshot updated + request_repaint()
    end
    U->>W: enqueue command (mpsc), await response event
```

Rules enforced by code review and tests:

1. **No blocking I/O on the main thread.** The egui/eframe event loop never blocks: the
   IPC worker runs on its own std thread (blocking socket reads) and communicates via an
   `Arc<Mutex<SharedState>>` snapshot plus an `mpsc` command channel.
2. **Worker never touches egui UI state.** It only parses JSON, updates the shared
   snapshot/event queue, and calls `egui::Context::request_repaint()` (a thread-safe
   handle) to wake the render loop.
3. **Coalescing.** `progress.tick` is stored per transfer id in a map and drained by the
   UI at its own frame rate; repaints are throttled with `request_repaint_after(100 ms)`
   (≤ 10 Hz) while syncing. `item.synced` increments counters; `conflict.detected`,
   `auth.required`, `delete.hold`, and `keyring.state` surface as non-coalesced prompts.
4. **Reconnect.** On EOF/socket error the worker backs off (1 s → 30 s, jitter) and
   reconnects, re-issuing `initialize` + `status.get` + `conflicts.list` before resuming
   updates. The UI stays responsive and shows `Reconnecting...`.
5. **Shutdown.** Closing the GUI closes the socket only; the daemon keeps syncing. A
   separate "Quit CloudAll (stop syncing)" action calls `shutdown` and confirms first.
6. **Request timeouts.** Every command has a 15 s timeout (30 s for `auth.start`); the UI
   offers retry instead of freezing.

### 10.2 Modules and views

| Module | Purpose | Key behaviors |
| :--- | :--- | :--- |
| `main.rs` / `app.rs` | eframe entry + app state | Window options, top bar, side navigation, panel routing, demo data |
| `ipc/` | IPC worker + JSON-RPC client | Unix socket / named pipe, `initialize`, NDJSON framing, reconnect, event queue |
| `ipc::coalesce` | progress coalescer | Per-transfer latest state, 4–10 Hz UI drain |
| `views::tray` | Status icon + menu | Status glyph (idle/syncing/paused/error/auth), pause 1 h / 24 h / until reboot, open main, conflict count badge, quit |
| `views::overview` | Pair list + live status | Per-pair state, pending counts, throughput, last sync, quick actions |
| `views::wizard` | Onboarding | Pick provider → auth (opens browser, shows `auth.start` URL, waits for event) → pick local folder → remote root → mode → first sync |
| `views::conflicts` | Conflict Center | List with path, kind, dates, sizes; preview local/remote/staging; Keep Local / Keep Remote / Keep Both / Dismiss; batch select; Undo; conflict copies |
| `views::settings` | Config | Bandwidth caps, schedules, poll interval, log level, telemetry toggle, mass-delete thresholds, ignore file editor |
| `views::logs` | Diagnostics | Tails `logs.tail`, filter level/category/pair, export redacted bundle, copy diagnostics |
| `views::auth_prompt` | Auth / keyring | Keyring locked → unlock guidance + Retry; `auth.required` → reauth button |
| `views::delete_hold` | Guardrail | Shows planned deletes, approve/cancel with explicit confirmation |

State is held in plain Rust view models (`SyncStatus`, `ConflictItem`, `TransferProgress`)
so rendering code stays declarative and unit tests can exercise the models without
spawning a window.

### 10.3 Platform integration

- **Linux:** StatusNotifierItem/AppIndicator via a tray-icon integration (`tray-icon` /
  `ksni`); autostart via `~/.config/autostart/cloudall.desktop`; daemon as
  `systemd --user` unit.
- **macOS:** menu bar extra; `launchd` agent plist; app bundle signed/notarized; dock icon
  hidden when tray-only.
- **Windows:** notification-area icon; HKCU Run entry or Task Scheduler task at logon;
  per-user SID pipe; DPI-aware manifest; no elevation of the daemon.

The GUI is built with Cargo in CI on every target platform alongside the daemon and CLI;
eframe/egui and the tray integration are pinned in `Cargo.lock`.

---

## 11. Security & Credentials

### 11.1 OAuth2 PKCE loopback flow

```mermaid
sequenceDiagram
    participant U as User / GUI
    participant D as cloudalld
    participant V as System browser
    participant P as Provider
    U->>D: auth.start {remote_id}
    D->>D: generate verifier, challenge (S256), state, ephemeral port
    D-->>U: {auth_url, flow_id}
    U->>V: open auth_url
    V->>P: authorize (scopes, challenge, state, redirect_uri=http://127.0.0.1:port/cb)
    P->>V: consent
    V->>D: GET /cb?code&state
    D->>D: verify state, close listener
    D->>P: POST token (code + verifier)
    P-->>D: access + refresh token
    D->>D: store secret in OS keyring
    D-->>U: auth.required cleared / status.changed
```

- Listener binds `127.0.0.1:0` only, accepts a single callback, times out after 5 min, and
  compares `state` in constant time.
- Scopes are least-privilege: GDrive `drive.file` is offered as the default with `drive` as an
  explicit opt-in for pre-existing folders/shared drives; Graph uses delegated `Files.ReadWrite`
  (+ Sites.ReadWrite.All only for SharePoint libraries, opt-in).
- Access tokens are held in memory only; refresh tokens live in the keyring. Refresh happens
  60 s before expiry; concurrent refreshes are single-flighted per remote.
- Non-OAuth providers use the same secret envelope: `secret` payloads are write-only through
  IPC, validated, and stored in the keyring; they are never written to config or logs.

### 11.2 Keyring layout

One keyring entry per remote/credential, service name `cloudall`:

| Account key | Contents (JSON envelope, versioned) |
| :--- | :--- |
| `cloudall/remotes/<remote-id>` | `{v:1, kind, refresh_token?, access_token?, expires_at?, key_pem?, passphrase?, username?, password?, client_cert?}` |
| `cloudall/ssh/<remote-id>/hostkey` | pinned host-key fingerprint when `known_hosts` is not used |
| `cloudall/ftp/<remote-id>` | FTP/FTPS credentials |
| `cloudall/smb/<remote-id>` | SMB credentials (when not using OS credential manager) |

- Linux: Secret Service over D-Bus (GNOME Keyring / KWallet). If the Secret Service is unavailable,
  the daemon reports `keyring unavailable` — it does **not** fall back to a plaintext file.
- macOS: Keychain Services, access from the daemon's code signature. First access after install
  may prompt the user; the daemon treats denial as `keyring_locked`.
- Windows: Credential Manager (DPAPI-backed, per-user scope).

### 11.3 Keyring lock-state machine

```mermaid
stateDiagram-v2
    [*] --> probing
    probing --> unlocked: secret read/write ok
    probing --> locked: Service locked / prompt denied
    probing --> unavailable: no Secret Service / no keychain
    locked --> unlocked: GUI prompt or `keyring retry`
    unlocked --> locked: session lock signal
    unlocked --> unavailable: backend gone
    locked --> unavailable: backend disappears
```

- `locked`/`unavailable` set the daemon state `keyring_locked`; remotes that need secrets show
  `auth_required`; pairs are **paused**, not errored, and queued intents remain in the outbox.
- The tray UI shows an unlock affordance and retries via `keyring.retry` (an IPC command
  that re-probes the backend without re-entering credentials when the store is merely locked).
- No secret is ever cached to disk, including in the SQLite databases. `events` and logs are
  redacted before insertion.

### 11.4 Transport verification policy

| Provider | Policy |
| :--- | :--- |
| HTTPS providers (GDrive, Graph, S3, WebDAV, FTPS) | TLS 1.2 minimum, TLS 1.3 preferred; system trust store + optional custom CA bundle (`tls.ca_bundle`); hostname verification on; no insecure-skip option exposed in the GUI |
| SFTP | `known_hosts` strict verification; unknown host → TOFU prompt in GUI with fingerprint; pinned entry in keyring; host-key mismatch is terminal until user resets the pin |
| SMB | SMB 3.x required by default, signing required, encryption preferred; SMBv1 disabled; NTLMv2 or Kerberos; no plaintext fallback without explicit override |
| FTP | **FTPS explicit TLS is the default**; plaintext FTP requires explicit `--insecure-ftp` plus a GUI warning and logs a redacted warning |
| WebDAV | HTTPS required by default; `http://` requires explicit override |

### 11.5 Optional E2EE vaults (v2.0 design reservation)

Reserved design so v1.0 schemas do not need breaking changes:

- **Key hierarchy:** vault master key (random 256-bit) → per-remote subkey via HKDF-SHA256
  with `info = vault_id || remote_id` → per-file key + 96-bit nonce (AES-256-GCM; XChaCha20-
  Poly1305 alternate chosen by header). Filename obfuscation: deterministic HMAC-SHA256 of the
  normalized path with the filename key, base32-encoded; directories carry a small plaintext
  header naming the vault and key id.
- **Envelope format:** `CLD1` magic + version + alg id + key id + nonce + ciphertext + tag;
  chunked AEAD with per-chunk nonces derived from (file nonce, chunk index) to permit streaming.
- **Recovery:** user-held recovery key (base32, 256-bit) wraps the master key; a recovery
  envelope is stored as a remote file in the vault root.
- **Schema reservation:** `nodes.content_hash` remains plaintext-of-ciphertext for sync
  identity; `nodes` gains `vault_id`/`cipher_alg` columns in a later migration; `outbox` ops
  carry `encrypted: true` so transfers can skip server-side hash verification.
- **Not in scope for v1.0:** no encryption code ships, and no config key is accepted yet.

### 11.6 Log redaction

Applied in the `tracing` layer and again before inserting into `events`:

- strip `Authorization`, `Cookie`, `Set-Cookie`, `Proxy-Authorization` headers and any
  `access_token`, `refresh_token`, `code`, `client_secret`, `password`, `passphrase` fields;
- URLs are rewritten to drop query strings except a redacted `?***`;
- user paths in exported bundles are replaced with `<pair-id>/<redacted>/<basename>` unless
  `logs.export {redact:false}` is explicitly requested (CLI `--no-redact`);
- email addresses and hostnames are masked in exported bundles (`a***@example.com`).

The `logs.export` bundle is a zip containing `daemon.log` (JSON lines), `events.jsonl`,
`diagnostics.json` (versions, platforms, queue depths, config with secrets omitted), and a
manifest with hashes.

---

## 12. Performance & Resource Engineering

### 12.1 Memory discipline

- No full-tree in-memory index. Each reconcile step reads one row by indexed path/remote id.
- Streaming transfer buffers: 256 KiB per active connection; hashing reuses the same buffer.
- Bounded channels and semaphores everywhere; `MAX_OPEN_FILES` capped (default 256) so local
  scans cannot exhaust descriptors.
- SQLite page cache capped per pair DB (~8 MB) and the control DB (~4 MB); WAL auto-checkpoint
  at 1000 pages.
- The GUI holds only view models for open forms and the coalescing map; the Logs form tails at
  most 2 000 events.

### 12.2 CPU discipline

- Hashing in `spawn_blocking`, chunk workers = `min(4, cores)`; SHA-256 uses the `sha2` crate's
  SHA-NI path when available.
- Multi-hash in one pass for uploads (sha256 + provider hash), so S3/WebDAV ETag verification
  costs no extra read.
- Stat-driven fast paths: unchanged size+mtime+inode skips hashing on local sweeps; remote
  entries with unchanged rev/etag/size skip metadata calls.
- Delta feeds avoid full scans on GDrive/OneDrive entirely; scan/poll backends use one listing
  call per directory (SFTP/SMB) or one paged prefix listing (S3/WebDAV/FTP).
- Idle pollers wake on a timer with jitter; no busy loops.

### 12.3 SQLite configuration

- Control DB and each pair DB: `WAL`, `synchronous=NORMAL`, `busy_timeout=5000`,
  `foreign_keys=ON`.
- Writes batched per reconcile cycle (up to 500 ops per transaction); reads use prepared
  statements cached per connection.
- Pair DB is opened read-write by the pair task only; diagnostics use a read-only connection
  with a short busy timeout.
- Periodic `PRAGMA wal_checkpoint(TRUNCATE)` at idle when the WAL exceeds 16 MB.

### 12.4 Network discipline

- Per-remote token bucket (upload and download independent), global bucket layered above;
  byte accounting is charged as bytes are read/written, not per request, so large transfers
  shape smoothly.
- Per-host connection cap (default 4, TLS handshake reuse via keep-alive pool).
- Jittered exponential backoff with a ceiling; `Retry-After` always wins over the bucket when
  longer.
- `If-Match`/`If-None-Match` on WebDAV/HTTP writes to avoid clobbering concurrent remote edits;
  a mismatch maps to `Conflict` and re-enters the decision table.
- Metered connection detection (v2.0 battery/thermal also): on platforms where a connection is
  reported metered, the pair supervisor suppresses background scans and large transfers unless
  the user overrides.

### 12.5 Scan strategy for large trees

- Local full sweep is iterative (explicit stack), not recursive, so deep trees cannot overflow
  the stack; entries stream directly into the decision pipeline in batches of 512.
- Remote scans page with a provider-specific page size; S3 `ListObjectsV2` pages 1 000 keys;
  WebDAV PROPFIND `Depth: 1` per directory with `Limit`/`offset` where supported.
- A scan pass is aborted if the pair is paused or the daemon is shutting down; it is marked
  incomplete and retried next cycle. Absence is never concluded from an incomplete scan.
- Trees beyond 100k nodes per pair trigger a log warning and a suggestion to split pairs;
  the design (indexed lookups, paged scans) still functions.

---

## 13. Observability & Diagnostics

- `tracing` spans per reconcile cycle, per outbox item, and per provider request, with fields
  `pair_id`, `node_id`, `op`, `remote_id`, `attempt`, `bytes`.
- Log sinks: rolling file (`daemon.log`, 10 MB × 5), stderr when foreground, and the `events`
  table (levels info+ only by default; debug/trace are never persisted to the DB to protect
  privacy and size).
- Counters exposed via `status.get` and `/metrics`-style text in `cloudall doctor --offline`:
  queue depth, active transfers, bytes in/out, conflicts open, retries by class, scan durations,
  DB sizes, watcher overflow count.
- `cloudall doctor` runs preflight checks: socket permissions, keyring availability, config
  validity, local root existence/writability, DB integrity (`PRAGMA quick_check` when offline),
  provider connectivity, clock skew warning.
- Crash diagnostics: panic hook writes a redacted backtrace to `logs/panic.log` and logs the
  last 50 cycle events from the in-memory ring.

---

## 14. Testing & Quality Strategy

### 14.1 Layers

| Layer | Scope | Tooling | Gate |
| :--- | :--- | :--- | :--- |
| Unit (core) | decision table, rename matcher, filters, path rules, conflict naming, backoff | `cargo test`, `proptest` | 100 % of decision table rows, property tests for convergence/idempotence |
| Integration (engine) | full reconcile against in-memory `MockProvider` + temp dirs | `tempfile`, `tokio::test` | scenario suite (§14.2) |
| Provider conformance | each adapter against a local emulator and optional live sandbox | MinIO (S3), OpenSSH (SFTP), Samba (SMB), nginx/Apache `mod_dav` (WebDAV), vsftpd/proftpd (FTPS), recorded HTTP fixtures (GDrive/Graph) | every adapter passes the shared conformance suite |
| Fault injection | injected failures at every boundary | `FaultInjector` wrapper + crash points | matrix in §14.3 |
| Fault-injected crash recovery | kill/restart at crash points, assert convergence and no loss | process harness | every crash point converges |
| IPC contract | schema validation + golden fixtures | `proto/ipc-examples`, JSON Schema | daemon and GUI test harness both validate |
| GUI unit | view models, coalescer, NDJSON parser, reconnect logic | `cargo test -p cloudall-gui` | parse/coalesce/reconnect tests |
| Soak | 10k+ files churn over hours | CI nightly | no divergence, memory bounded, no stuck outbox |

### 14.2 Core scenario suite

Each scenario runs the same assertion harness: after operations on both sides and a quiescent
reconcile, **local tree == remote tree == base state**, no open conflicts (unless expected), no
outbox items, and no staging remnants.

- create / edit / delete / rename file and directory on each side, both modes;
- rename of a large file (≥ 1 GiB) must not re-transfer (assert zero bytes uploaded);
- move a directory subtree on the remote (delta provider and scan provider variants);
- simultaneous edit on both sides → conflict copy name, content, and resolution actions;
- delete on one side + edit on the other → delete/modify conflict, data preserved;
- case-only rename on macOS/Windows; case collision from case-sensitive remote;
- duplicate names on GDrive; `forbidden_chars` on OneDrive path; path length overflow;
- `.cloudallignore` add/remove/negation and ignored-file preservation on both sides;
- sync mode suppression in all four modes;
- mass-delete threshold trip, hold, approve, cancel;
- quota exceeded, 401 refresh failure, revoked refresh token, keyring locked mid-sync;
- local root missing/unmounted → no deletes dispatched;
- crash during upload, during download commit, during rename, between intent and effect;
- two pairs sharing one remote; two daemons pointing at the same pair (second must detect lock
  and refuse — pair lock file + `flock`);
- clock skew between client and server beyond mtime tolerance;
- watcher overflow (drop events) → drift sweep recovers.

### 14.3 Fault-injection matrix

| Boundary | Injections | Expected result |
| :--- | :--- | :--- |
| Local FS | ENOSPC mid-write, EACCES, file deleted mid-read, rename across devices, disk full during staging | transfer fails with `Local`, temp cleaned, retry or terminal error, no partial commit |
| Provider HTTP | 429 with/without `Retry-After`, 500/503, connection reset mid-body, truncated response, slow drip | classified, backoff honored, resume without re-uploading completed parts |
| Provider delta | expired cursor (`410`), duplicate entries, entries out of order, missing parent, deleted-before-created | full resync path, idempotent application, parent-before-child ordering |
| Auth | refresh 400 `invalid_grant`, expiry during transfer, keyring locked at startup | `auth.required` emitted, remote paused, state recoverable |
| Process | SIGKILL at every crash point in `transfer_*` and `apply_*`, power-loss simulation on SQLite (`synchronous=NORMAL`) | restart converges, no duplicate remote objects, no lost local bytes |
| IPC | client disconnect mid-request, slow reader, malformed frame, oversized frame | daemon survives, connection closed, other clients unaffected |
| Environment | clock jump, network down/up, DNS failure, TLS cert rotation, proxy | retry classes correct, no busy loop |

Crash points are compiled in behind a debug/test feature and selected by
`CLOUDALL_CRASH_AT=<point>`; the harness asserts the crash occurred, restarts the daemon, and
runs convergence assertions.

### 14.4 Property tests

- **Convergence:** for arbitrary sequences of create/edit/delete/rename on both sides with a
  correct deterministic provider model, after quiescence local == remote == base.
- **Idempotence:** reconciling twice with no changes performs zero transfers and zero outbox
  writes.
- **No loss:** for any operation sequence, every distinct content written by the user on
  either side is present in local or remote (or in the conflict staging) after quiescence.
- **Rename non-amplification:** a rename of a file of size S triggers at most O(1) metadata
  calls and 0 bytes of transfer on delta providers.

### 14.5 CI gates

- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` (unit + integration),
  `cargo deny` (license/advisory), `cargo audit`.
- Provider conformance suites across emulators (containerized).
- Crash-point suite (subset on PRs, full on nightly).
- IPC schema drift check.
- GUI build and unit tests (`cargo test -p cloudall-gui`) on PRs touching
  `crates/cloudall-gui/`.
- 10k-file soak on nightly with published metrics; memory growth budget 0 % over baseline.

---

## 15. Build, Packaging & Release

### 15.1 Cargo workspace

```toml
[workspace]
resolver = "2"
members = ["crates/cloudall-core", "crates/cloudall-providers", "crates/cloudalld", "crates/cloudall"]

[workspace.dependencies]
tokio = { version = "1", features = ["rt-multi-thread","macros","fs","net","time","sync","process"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
rusqlite = { version = "0.32", features = ["bundled"] }
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls","json","stream"] }
tracing = "0.1"

[profile.release]
lto = "thin"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

### 15.2 Targets and artifacts

| Target | Artifacts |
| :--- | :--- |
| `x86_64-unknown-linux-gnu` | `cloudalld`, `cloudall`, `.deb`/`.rpm`, systemd user unit, `.desktop`, GUI binary |
| `aarch64-unknown-linux-gnu` | same (cross-compiled) |
| `aarch64-apple-darwin`, `x86_64-apple-darwin` | universal app bundle + daemon, launchd plist, notarized DMG |
| `x86_64-pc-windows-msvc` | `cloudalld.exe`, `cloudall.exe`, GUI exe, signed MSI |

- Linux service: `cloudalld.service` (user unit) with `Restart=on-failure`, `StateDirectory=`/
  `RuntimeDirectory=cloudall`, `NoNewPrivileges=yes`, `ProtectSystem=strict` (with writable
  data/log dirs), `PrivateTmp=yes`.
- macOS: `~/Library/LaunchAgents/com.cloudall.syncd.plist` (`RunAtLoad`, `KeepAlive`), app
  sandbox disabled but hardened runtime enabled with only the needed entitlements.
- Windows: per-user install (no elevation), MSI with shortcut and optional autostart; SID
  pipe; Credential Manager access; no service (daemon runs in user session, matching keyring
  availability).

### 15.3 Release engineering

- Reproducible builds with locked toolchain and `Cargo.lock`; release artifacts carry a
  `VERSION` manifest, SBOM (`cargo cyclonedx`), and SHA-256 checksums.
- Signing: Linux GPG/minisign over checksum file; macOS Developer ID + notarization; Windows
  Authenticode on daemon, CLI, GUI, and MSI.
- Versioning: all components share the product version; IPC protocol version is independent
  (`1.x`) and only the major is breaking. The daemon refuses to start if the DB schema is
  newer than it supports; older schemas are migrated forward transactionally.
- Release checklist: full test matrix green, soak metrics attached, SBOM + checksums + signatures
  published, docs updated (`OPERATIONS.md`, migration notes), upgrade from prior version tested
  with a populated state directory, rollback path documented (restore backup of `state.db` and
  `pairs/`; artifacts keep migrations additive-only within a major).

---

## 16. Risks, Decisions & Open Questions

### 16.1 Key decisions (ADR summary)

| # | Decision | Rationale |
| :--- | :--- | :--- |
| D1 | Single `cloudalld` with per-pair serialized reconciliation, shared transfer pool | Correctness (no concurrent base-state mutation) with bounded concurrency and memory |
| D2 | Control DB + one DB per pair | Smaller WAL checkpoints, per-pair lock isolation, contained corruption |
| D3 | Durable intent outbox before side effects; base advances only after verification | Crash safety and idempotent replay; basis for all fault tests |
| D4 | Remote version wins canonical slot on conflict; local divergence preserved as synced conflict copy | Non-destructive by default; conflict copies are ordinary files the user can manage |
| D5 | Gitignore-style ignore file, tracked files are only untracked (never deleted) when ignored | Safe, predictable behavior; matches user expectations |
| D6 | `rustls` everywhere, no OpenSSL | Cross-distro reliability and simpler FIPS/custom-CA story |
| D7 | Hand-rolled GDrive/Graph REST clients | Small surface, fewer breaking dependency updates, explicit rate-limit control |
| D8 | NDJSON JSON-RPC 2.0 over socket/pipe | Language-agnostic for GUI/CLI clients, trivially testable with `nc`/scripts, versioned handshake |
| D9 | Keyring-only secrets, never disk fallback | Product security requirement; lock state is a first-class daemon state |

### 16.2 Risks

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| Google Drive / Graph API changes | Adapter breakage | Record/replay fixtures, contract tests against live sandbox nightly, thin adapters, capability flags |
| Provider quotas & throttling | Slow sync, user frustration | Token buckets, `Retry-After`, jitter, delta feeds instead of polling |
| SMB crate maturity | Feature gaps (Kerberos, encryption) | Evaluate `smb-rs` vs FFI early in M3; capability-gate; document unsupported combinations |
| SQLite corruption on power loss | Pair state loss | `synchronous=NORMAL` with WAL is safe against process crash; `PRAGMA quick_check` at boot; per-pair rebuild from full scan (local+remote) as recovery path |
| Mass-delete false positives | Blocked sync | Conservative defaults with clear UI; local-root-missing protection |
| egui/eframe API churn | GUI build failures | Pin eframe version in `Cargo.lock`, update deliberately, `cargo check --workspace` in CI |
| Path/case semantics across platforms | Duplicate or lost files | Normalization layer, case-collision conflicts, extensive cross-platform scenario tests |

### 16.3 Open questions (to resolve during M1/M2)

1. **iCloud Drive (v2.0):** no viable public API path yet; keep as research spike (app-specific
   password + CalDAV/CardDAV are not file APIs). Track before committing scope.
2. **SMB crate choice:** `smb-rs` feature coverage vs `libsmbclient` FFI (licensing, static
   linking). Decide in M3 spike.
3. **GDrive scope default:** `drive.file` (least privilege, but cannot adopt pre-existing
   folders) vs `drive`. Proposal: offer both, default `drive.file`, wizard explains the
   trade-off, `drive` as an opt-in for “adopt existing Drive”.
4. **Windows daemon model:** per-user session process (chosen) vs Windows service with
   service-account keyring. Keyring access favors per-user; confirm with a prototype in M1.
5. **Trash handling on Windows:** use a Rust helper (`trash` crate or Windows
   `IFileOperation` via the `windows` crate) exposed over IPC (`trash.put`) rather than
   duplicating platform FFI in the GUI.
6. **Conflict copy upload:** always upload the conflict copy (chosen, keeps both sides
   identical) vs local-only. Chosen behavior increases storage but is predictable.

---

## 17. Appendices

### A. Defaults

| Setting | Default |
| :--- | :--- |
| Debounce window | 1 500 ms |
| Remote poll interval | 5 m ± 20 % jitter |
| Full local drift sweep | 6 h |
| Multipart threshold | 8 MiB |
| Chunk size | 4 MiB |
| Part workers | 4 |
| Connections per remote | 4 |
| Transport buffer | 256 KiB |
| Outbox backoff | 1 s → 5 m, jitter ±20 %, max attempts ∞ until terminal class |
| Mass-delete thresholds | 100 files / 1 GiB / action `pause` |
| Conflict copy format | `<stem> (conflict YYYY-MM-DD - <host>).<ext>` |
| `.cloudall-trash` retention | 30 days |
| Progress push rate | ≤ 10 Hz (GUI coalesces to 4–10 Hz) |
| IPC frame limit | 1 MiB |
| Max open files | 256 |
| SQLite cache per pair DB | 8 MB |
| WAL checkpoint | 1 000 pages / 16 MB idle truncate |

### B. Glossary

| Term | Meaning |
| :--- | :--- |
| Base state | Last synced state persisted per pair; the third leg of the 3-way merge |
| Node | A tracked file or directory in the pair DB with a stable CloudAll id |
| Outbox | Durable queue of intended operations persisted before side effects |
| Delta feed | Provider API that returns changes since a cursor (GDrive changes, Graph delta) |
| Scan/poll | Enumerating the remote tree to diff against base (S3, SFTP, SMB, WebDAV, FTP) |
| Conflict copy | A new file preserving the losing side of a divergence |
| Tombstone | A deleted node record retained to detect delete/modify races |
| Staging | Daemon-local scratch area for atomic writes, resumable temps, and manual conflict copies |
| Hold | A paused mass-delete pending user approval |
| Pair | A mapping of one remote root to one local root with a sync mode |

### C. Traceability to specification sections

| Spec section | This document |
| :--- | :--- |
| §2 Architecture & IPC | §3, §4, §8 |
| §3 Sync engine & data integrity | §5, §6 |
| §4 Backends & protocol matrix | §7 |
| §5 Security & credentials | §11 |
| §6 Performance, networking, VFS | §2, §12, §11.5 |
| §7 Feature tracker | Implemented via §6, §7, §8, §16.3 reservations |
| §8 Milestones | Mapped to §14.5 CI gates and §15 release engineering |
