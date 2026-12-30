# Changelog

All notable changes to CloudAll are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Lazarus GUI first slice: `cloudallipcclient` (Unix socket transport, `initialize`
  handshake, periodic `status.get`, push-event queue, reconnect backoff),
  `cloudallstatusmodel` view model, main window with tray icon (close hides to
  tray), and `cloudall.lpi` project file. Windows named-pipe transport is still
  pending.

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
- Lazarus / Free Pascal GUI scaffold (`ui/lazarus/`).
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
