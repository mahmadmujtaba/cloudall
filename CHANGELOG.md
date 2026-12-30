# Changelog

All notable changes to CloudAll are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- In-app Google sign-in: sidebar **Sign in with Google** opens the default
  browser for OAuth consent, completes the loopback callback, updates the
  connected account list, and requires no REST interaction from the user.

- Real Google Drive provider (`cloudall-providers::gdrive`): OAuth2 PKCE S256
  authorization-code flow with loopback callback, encrypted/keyring token
  storage (file fallback for portable homes), automatic token refresh, Drive
  `about`/`files.list` scanning, resumable uploads, media downloads, folder
  creation, trash-based deletes, and MD5 change detection.
- Daemon Google Drive auth REST endpoints: `POST
  /api/v1/remotes/{id}/auth/start`, `GET /api/v1/auth/{flow_id}`, and
  `DELETE /api/v1/remotes/{id}/auth`; `gdrive` remotes now use the real
  provider while other kinds remain on the mock provider.

- Daemon REST API implemented in `cloudalld` with `axum` (replaces the
  planned JSON-RPC socket): `/health`, `/api/v1/status`, `/api/v1/remotes`,
  `/api/v1/pairs`, `/api/v1/sync/now`, `sync/pause`, `sync/resume`, and
  `/api/v1/events`; documented in `docs/DAEMON_REST_API.md`.
- Daemon configuration (`config.toml`), platform paths (`CLOUDALL_HOME`),
  SQLite control DB and per-pair base-state DBs, mock provider backed by a
  remote directory, and a bidirectional sync engine with create/update/delete
  propagation, trash for local deletes, and keep-both conflict copies.
- `cloudall-gui` now embeds the daemon in the same process and talks to it
  over localhost HTTP; the status bar shows live daemon state.
- Core `hash`, `path`, and `merge` modules implemented with unit tests.

- Interactive mock provider backend in `cloudall-gui`: browsable local and
  cloud folder trees for Google Drive, OneDrive, and iCloud Drive with folder
  navigation/history, selection-aware preview, grid/list views, and working
  toolbar actions (new file/folder, upload, download, share, copy, move,
  delete).
- Live simulated transfer queue: queued transfers start automatically, progress
  updates over time, pause/resume/cancel work per item and globally, and
  completed transfers are delivered into the mock destination provider.
- Functional sync jobs, shared links, snapshots, activity log, and global
  search: create/run/delete jobs, create/copy/revoke/delete links, create/
  restore/delete snapshots, clear activity, and search across mock files,
  jobs, links, and snapshots.
- Modal dialogs for creating files/folders, sync jobs, and shared links, plus
  status-bar feedback for every action.

- `scripts/check.sh` verifying formatting, clippy (`-D warnings`), and
  `rust-analyzer diagnostics`, now required by CI alongside the existing
  checks.

## [0.2.0] - 2026-12-30

### Added

- `cloudall-gui` crate: an `egui`/`eframe` desktop demo following the design 2
  prototype: top command/search bar, navigation with cloud accounts, dual-pane
  file manager with selection, preview/details panel, transfer queue table, and
  status bar.
- Settings page with compact dropdown controls:
  - resolution scaling factors 80, 90, 95, 100, 105, 110, 120, 150, and 200%.
  - system font loaded from the OS default (via fontique generic families) and
    a searchable dropdown of installed system fonts to switch the UI typeface.
  - 20 theme presets with dark and light variants in one dropdown (Linux 10:
    Breeze, Adwaita, Arc, Materia, Numix, Pop!_OS, Dracula, Nord, Gruvbox,
    Catppuccin; Windows 5: 11, 10, 8.1, 7, XP; macOS 5: Sequoia, Sonoma,
    Ventura, Monterey, Big Sur). Theme colors drive icons as well.
  - user choices (theme variant, scaling, font, sync preferences) are persisted
    to `cloudall/gui-settings.json` and restored on next launch.

- Remaining navigation pages in `cloudall-gui` are fully implemented:
  Overview (stat cards, active transfers, recent activity, sync job summary),
  Sync Jobs (job table with active toggles), Transfers (queue table with
  progress, speed, ETA, and status), Activity (filterable/searchable log),
  Shared Links (link table with revoke/restore), and Snapshots (restore-point
  table with create/restore/delete).

### Changed

- Replaced the earlier desktop GUI approach with the Rust `egui`/`eframe` GUI.
- Enabled thin LTO, single codegen unit, and symbol stripping for release
  builds.

## [0.1.0] - 2026-12-30

Initial scaffold release. No syncing behavior is implemented yet.

### Added

- Product and technical specification (`docs/cloudall_full_specification.md`).
- Technical design document covering architecture, schemas, sync algorithms,
  provider contract, IPC, security, testing, and release engineering
  (`docs/TECHNICAL_DESIGN.md`).
- MIT license.
- Cargo workspace with four crates:
  - `cloudall-core` — domain model and module skeletons for merge, state,
    outbox, filters, hashing, path rules, and file journaling.
  - `cloudall-providers` — `CloudProvider` trait, capabilities, hash strategy,
    error taxonomy, and stubs for Google Drive, OneDrive, S3, SFTP, SMB, WebDAV,
    FTP.
  - `cloudalld` — daemon binary scaffold.
  - `cloudall` — CLI binary scaffold.
- Versioned IPC contract skeleton (`proto/rpc-v1.schema.json`).
- Shared test directories for fixtures and fault-injection scenarios (`tests/`).
- Project README, version file, and this changelog.
- CI workflow (`.github/workflows/ci.yml`) running on pull requests and pushes to
  `master`: formatting, clippy, schema/version checks, and cross-OS build/tests.
- Release workflow (`.github/workflows/release.yml`) that creates a `vX.Y.Z` tag
  from `VERSION` on merge to `master` and publishes platform packages to GitHub
  Releases.
- Packaging scripts (`scripts/`) for `.deb` (dpkg-deb), `.rpm` (rpmbuild),
  macOS `.tar.gz`/`.dmg`, and Windows `.zip`, all driven by `VERSION`.
- systemd user unit for the daemon (`packaging/systemd/cloudalld.service`).

[Unreleased]: https://github.com/mahmadmujtaba/cloudall/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/mahmadmujtaba/cloudall/releases/tag/v0.1.0
