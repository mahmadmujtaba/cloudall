# CloudAll — Full Product & Technical Specification

**A Cross-Platform Bidirectional Cloud & Network Storage Synchronization Engine**

| Property | Value |
| :--- | :--- |
| **Product Name** | CloudAll |
| **Document Version** | 1.0 |
| **Date** | December 30, 2026 |
| **Core Daemon / CLI** | `cloudalld` / `cloudall` (Rust) |
| **Desktop Frontend** | `cloudall-gui` (Rust native `egui`/`eframe` client over local IPC) |
| **Target Platforms** | Linux (`x86_64`, `ARM64`), macOS (`arm64`, `x86_64`), Windows (`x86_64` Win 10/11) |

---

## 1. Executive Summary & Vision

**CloudAll** is a cross-platform, all-in-one (AIO), bidirectional cloud and network storage synchronization engine built for consumers, developers, and prosumers.

It solves two specific gaps:
1. **Linux-Gap Commercial Clouds:** Targets major cloud providers that **do not** ship an official native Linux desktop sync client—primarily **Google Drive** (Personal & Shared Drives) and **OneDrive / Microsoft 365** (Personal, Business, SharePoint), with **iCloud Drive** tracked for feasibility. Providers with official native Linux desktop clients (such as Dropbox) are intentionally **excluded**.
2. **Open & LAN Storage Protocols:** Treats self-hosted, open, and local-network storage as first-class citizens alongside commercial clouds: **S3-Compatible**, **SFTP / SSH**, **SMB / Samba**, **WebDAV** (Nextcloud/ownCloud), and **FTP / FTPS**.

To keep memory and CPU footprint minimal while maintaining crash isolation and zero browser-engine bloat, CloudAll separates a headless **Rust sync daemon (`cloudalld`)** from a native **Rust `egui`/`eframe` tray & settings GUI** communicating over versioned local IPC.

---

## 2. System Architecture

### 2.1 Component Separation
* **`cloudalld` (Rust Daemon):** Owns all networking (`tokio`), provider adapters, OS filesystem watchers, 3-way merge reconciliation, SQLite (WAL) base-state databases, resumable transfers, rate limiting, OS keyring access, and the IPC server. Target idle RSS: ~15–40 MB depending on queue size.
* **`cloudall` (Rust CLI):** Scriptable command-line client talking to `cloudalld` over the same IPC channel. Supports JSON output, exit codes, pre/post-sync hooks, and automation.
* **`cloudall-gui` (Rust `egui`/`eframe` GUI):** Thin native desktop client rendered with `egui`/`eframe` (no browser engine) for account onboarding, folder-pair mappings, conflict resolution, bandwidth schedules, and diagnostics. Can be closed completely without interrupting background syncing.

### 2.2 Local IPC Contract
* **Transport:**
  * **Linux / macOS:** Unix domain socket at `$XDG_RUNTIME_DIR/cloudall/syncd.sock` (fallback: `~/.local/share/cloudall/syncd.sock`), permissions `0600`.
  * **Windows:** Named Pipe `\\.\pipe\cloudall-syncd-<sid>`, scoped to the current user's SID.
* **Wire Protocol:** Versioned newline-delimited **JSON-RPC 2.0 (NDJSON)** with a `protocol_version` handshake on connect.
* **Message Categories:**
  * *Commands (GUI/CLI → `cloudalld`):* `auth.start`, `remote.add`, `sync.pause`, `sync.resume`, `conflict.resolve`, `config.set`.
  * *Queries (GUI/CLI → `cloudalld`):* `status.get`, `remotes.list`, `conflicts.list`, `logs.tail`.
  * *Push Events (`cloudalld` → GUI):* `progress.tick`, `item.synced`, `conflict.detected`, `auth.required`, `rate_limited`.
* **GUI Threading Rule:** Run the blocking IPC reader on a dedicated worker thread, publish updates through a synchronised status snapshot, and wake the egui render loop via `Context::request_repaint()`, coalescing high-frequency `progress.tick` events to ~4–10 Hz.

### 2.3 Suggested Repository Layout
```text
cloudall/
├── Cargo.toml
├── crates/
│   ├── cloudall-core/      # 3-way merge, SQLite WAL, conflict rules, crypto overlay
│   ├── cloudall-providers/ # gdrive, onedrive/m365, s3, sftp, smb, webdav, ftp
│   ├── cloudalld/          # headless daemon, IPC server, keyring, OS watchers
│   ├── cloudall/           # CLI client
│   └── cloudall-gui/       # egui/eframe GUI (app state, IPC worker, views, tray)
├── proto/
│   └── rpc-v1.schema.json
└── docs/
```

---

## 3. Core Sync Engine & Data Integrity

### 3.1 Three-Way Merge Model
CloudAll reconciles three independent states instead of relying on naive timestamps:
1. **Base State (SQLite WAL per account/pair):** Last known synced state (`remote_id`, `parent_remote_id`, `local_rel_path`, `content_hash`, `size`, `remote_rev/etag`, `local_mtime`, `inode/file_id`, `sync_state`).
2. **Local State:** OS filesystem watchers (`inotify`/`fanotify` on Linux, `FSEvents` on macOS, `ReadDirectoryChangesW` on Windows) with 500ms–2s debouncing, paired with periodic reconciliation sweeps.
3. **Remote State:** Push/delta APIs where available; bounded-concurrency scan/poll diffing on stateless/legacy protocols.

### 3.2 Integrity & Safety Mechanisms
* **Rename & Move Detection:** Correlates content hashes, file IDs/inodes, and delta parent pointers so moving large folders avoids unnecessary re-uploads/re-downloads.
* **Content-Addressed Hash Verification:** Validates provider-native hashes (MD5/SHA1 for GDrive, `QuickXorHash` for OneDrive, ETags/checksums for S3/WebDAV) plus local chunked hashing.
* **Atomic Transfers & Resumable Uploads:** Writes downloads to hidden temp files (e.g., `.sync-tmp-xxx`), verifies hash, and commits via atomic `rename()`. Large uploads use resumable multipart/chunked transfers surviving restarts.
* **Non-Destructive Conflict Center:** When both Base→Local and Base→Remote diverge, creates a conflict copy (`file (conflict YYYY-MM-DD - host).ext`) and queues resolution actions (`Keep Local`, `Keep Remote`, `Keep Both`, batch resolve, undo).
* **Trash-First Deletes & Mass-Delete Guardrails:** Maps deletes to provider trash where supported (or `.cloudall-trash` on S3/SFTP/SMB/FTP) and pauses/prompts when deletes exceed configured file-count or byte-size thresholds.
* **Ignore & Sync Modes:** `.cloudallignore` (gitignore-style globs), regex/size filters, and per-pair modes (`Bidirectional`, `Mirror Upload`, `Mirror Download`, `One-Way Archive`).

---

## 4. Target Backends & Protocol Matrix

The unified `CloudProvider` trait separates **delta/change-stream backends** from **scan/poll backends** so servers without native change feeds aren't overwhelmed.

| Backend | Category | Change Detection | Key Quirks & Requirements |
| :--- | :--- | :--- | :--- |
| **Google Drive** | Linux-Gap Cloud | `changes.list` (`pageToken`) | Personal & Shared Drives; duplicate filenames allowed; export/skip rules for Docs/Sheets/Slides; `403/429` exponential backoff |
| **OneDrive / M365** | Linux-Gap Cloud | Graph `/drive/root/delta` | Consumer, Business & SharePoint libraries; `QuickXorHash`; forbidden chars (`" * : < > ? / \ \|`); path length limits; `Retry-After` headers |
| **S3-Compatible** | Open / Object | Scan/poll (prefix listing) | AWS, MinIO, Ceph, Garage, etc.; SigV4; multipart upload; ETag/checksum validation |
| **SFTP / SSH** | Open / Remote | Scan/poll | Strict `known_hosts` TOFU/pinning; Ed25519/RSA keys & SSH agent; atomic rename |
| **SMB / Samba** | LAN / NAS | Scan/poll (lease/oplock aware) | Prefer SMB 3.x with signing/encryption (disable SMBv1 by default); NTLM/Kerberos; case-insensitivity & byte-range locks |
| **WebDAV** | Open / Self-Hosted | `PROPFIND` + ETag diff | Nextcloud / ownCloud compatible; `If-Match` where supported; TLS verification |
| **FTP / FTPS** | Legacy / Open | `MLSD` / `mtime`+size poll | Default to **FTPS (explicit TLS)**; warn on plaintext FTP; passive mode & `OPTS UTF8` |
| **iCloud Drive** | Linux-Gap Cloud | Feasibility pending (v2.0) | Track auth/API limits before committing to release |

---

## 5. Security, Privacy & Credentials

* **OAuth2 + PKCE Loopback:** Uses short-lived local listener (`http://127.0.0.1:<ephemeral-port>`), state/CSRF checks, least-privilege scopes, and automatic token rotation. Never asks for raw cloud passwords.
* **Zero Plaintext Secrets:** All OAuth refresh tokens, S3 secret keys, SSH passphrases, SMB/FTP credentials live strictly in the **OS native keyring**:
  * Linux: `Secret Service` / D-Bus (GNOME Keyring / KWallet)
  * macOS: Keychain
  * Windows: Credential Manager (DPAPI)
* **Keyring Lock Recovery:** If `cloudalld` autostarts before the desktop session unlocks the keyring, it enters a graceful `locked/needs_auth_unlock` state and notifies the CloudAll tray instead of failing silently.
* **Direct-to-Provider TLS:** All traffic flows directly between the user's device and the target server/cloud over TLS 1.3 (no CloudAll relay server). Supports strict SSH host-key verification, SMB 3.x encryption, and custom CA trust.
* **Optional Client-Side E2EE Vaults (v2.0):** Modular per-folder encryption overlay (AES-256-GCM or XChaCha20-Poly1305) with filename obfuscation and recovery keys.
* **Privacy Controls:** Redacted log export, local-only telemetry toggle, and optional PIN/OS-auth gate for opening settings.

---

## 6. Performance, Networking & Virtual Filesystem

* **Adaptive Rate Limiting:** Per-provider token buckets, `Retry-After` compliance, jittered exponential backoff, and per-host connection caps.
* **Bandwidth & Scheduling:** Global and per-remote upload/download caps, quiet hours, quick pause (`1h` / `24h` / `until reboot`), and metered/hotspot Wi-Fi suppression.
* **Battery & Thermal Awareness (v2.0):** Reduce background indexing/transfers on low battery or thermal throttling.
* **Virtual Filesystem / On-Demand Placeholders (v2.0):**
  * Windows: Cloud Files API (`CfApi`)
  * macOS: `FileProvider` extension
  * Linux: `FUSE` / `fuse3` overlay
  * Pinning (`Always Keep on This Device` vs. `Free Up Space`) and LRU auto-eviction at low-disk watermarks.

---

## 7. Master Feature & Progress Tracker

**Status Legend:** `[ ]` Not Started · `[~]` In Progress · `[x]` Done · `[!]` Blocked  
**Priority:** `P0` Release-Critical · `P1` High Value · `P2` Scale / Differentiator  
**Wave:** `v1.0` Core Gap & Open/LAN Sync · `v2.0` VFS, E2EE & Snapshots · `v3.0` LAN Peer & Ecosystem

### 7.1 Providers & Open/LAN Protocols
| ID | Backend / Feature | Priority | Wave | Status | % | Notes / Owner |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `PRV-GD` | Google Drive (Personal & Shared Drives) | P0 | v1.0 | `[ ]` | 0% | |
| `PRV-OD` | OneDrive & M365 (Personal, Business, SharePoint) | P0 | v1.0 | `[ ]` | 0% | |
| `PRV-S3` | S3-Compatible (AWS, MinIO, Ceph, Garage) | P0 | v1.0 | `[ ]` | 0% | |
| `PRV-SF` | SFTP / SSH (`known_hosts`, keys, agent) | P0 | v1.0 | `[ ]` | 0% | |
| `PRV-SM` | SMB / Samba (SMB 3.x, NTLM/Kerberos) | P0 | v1.0 | `[ ]` | 0% | |
| `PRV-WD` | WebDAV (Nextcloud / ownCloud) | P1 | v1.0 | `[ ]` | 0% | |
| `PRV-FT` | FTP / FTPS (explicit TLS default) | P1 | v1.0 | `[ ]` | 0% | |
| `PRV-IC` | iCloud Drive (feasibility & bridge) | P2 | v2.0 | `[ ]` | 0% | |
| `PRV-MA` | Multi-Account & Multi-Endpoint Profiles | P0 | v1.0 | `[ ]` | 0% | |

### 7.2 Core Sync Engine
| ID | Feature | Priority | Wave | Status | % | Notes / Owner |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `ENG-01` | 3-Way Merge Engine (SQLite WAL) | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-02` | Rename & Move Detection | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-03` | Content Hash Verification | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-04` | Atomic Temp-File Commit | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-05` | Resumable Chunked Transfers | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-06` | Conflict Copies & Queue | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-07` | Conflict Resolution Actions & Batch Undo | P1 | v1.0 | `[ ]` | 0% | |
| `ENG-08` | Trash-First Deletion | P0 | v1.0 | `[ ]` | 0% | |
| `ENG-09` | Mass-Delete Guardrails | P1 | v1.0 | `[ ]` | 0% | |
| `ENG-10` | Checkpoints & Point-in-Time Rollback | P1 | v2.0 | `[ ]` | 0% | |
| `ENG-11` | `.cloudallignore`, Filters & Sync Modes | P1 | v1.0 | `[ ]` | 0% | |

### 7.3 Cross-Platform OS & Virtual Filesystem
| ID | Feature | Priority | Wave | Status | % | Notes / Owner |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `OS-01` | Linux (`inotify`, `systemd --user`, tray) | P0 | v1.0 | `[ ]` | 0% | |
| `OS-02` | macOS (`FSEvents`, `launchd`, signing) | P0 | v1.0 | `[ ]` | 0% | |
| `OS-03` | Windows (`ReadDirectoryChangesW`, SID pipe) | P0 | v1.0 | `[ ]` | 0% | |
| `VFS-01` | Linux `FUSE` / `fuse3` Mount | P2 | v2.0 | `[ ]` | 0% | |
| `VFS-02` | Windows `CfApi` / macOS `FileProvider` | P1 | v2.0 | `[ ]` | 0% | |
| `VFS-03` | Pinning & Disk Watermark Eviction | P1 | v2.0 | `[ ]` | 0% | |

### 7.4 Security, Networking, IPC, GUI & Release
| ID | Feature | Priority | Wave | Status | % | Notes / Owner |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `SEC-01` | OAuth2 PKCE & OS Native Keyring | P0 | v1.0 | `[ ]` | 0% | |
| `SEC-02` | SSH `known_hosts`, SMB Signing & TLS | P0 | v1.0 | `[ ]` | 0% | |
| `SEC-03` | Keyring Lock-State Recovery | P0 | v1.0 | `[ ]` | 0% | |
| `SEC-04` | Client-Side E2EE Vaults | P1 | v2.0 | `[ ]` | 0% | |
| `SEC-05` | Direct TLS 1.3 & Redacted Logs | P0 | v1.0 | `[ ]` | 0% | |
| `NET-01` | Rate Limits, Pools & Schedules | P0 | v1.0 | `[ ]` | 0% | |
| `IPC-01` | Versioned NDJSON RPC Contract | P0 | v1.0 | `[ ]` | 0% | |
| `GUI-01` | Desktop GUI (egui/eframe): Tray, Wizards & Conflict Center | P0 | v1.0 | `[ ]` | 0% | |
| `CLI-01` | `cloudall` CLI, JSON Output & Hooks | P1 | v1.0 | `[ ]` | 0% | |
| `PKG-01` | Cross-OS CI Builds, SBOM & Checksums | P0 | v1.0 | `[ ]` | 0% | |
| `TST-01` | Fault-Injection Simulation Suite | P0 | v1.0 | `[ ]` | 0% | |
| `SDK-01` | Versioned Provider Plugin SDK | P2 | v3.0 | `[ ]` | 0% | |

---

## 8. Milestones & Acceptance Criteria

| Milestone | Deliverable | Acceptance Criteria |
| :--- | :--- | :--- |
| **M1: Skeleton & IPC** | `cloudalld` + GUI tray handshake, SQLite schema, keyring stub | Daemon starts/stops cleanly; GUI connects over socket/pipe and closes without killing `cloudalld`. |
| **M2: Core Engine + First Backends** | 3-way merge, CLI, Google Drive + OneDrive/M365 | Create, edit, move, rename, delete, and conflict-copy round-trips pass; survives mid-upload drops. |
| **M3: Open & LAN Protocols** | S3, SFTP/SSH, SMB/Samba, WebDAV, FTP/FTPS | All backends pass scan/poll reconciliation, hash/size checks, and credential isolation tests. |
| **M4: GUI & Hardening** | Full GUI UX, `.cloudallignore`, bandwidth caps, fault suite | Zero plaintext secrets on disk; all conflict actions work; 10k+ file soak test passes. |
| **M5: Release v1.0** | Signed/checksummed installers for Linux, macOS, Windows | Clean install, autostart, keyring unlock recovery, and docs verified. |