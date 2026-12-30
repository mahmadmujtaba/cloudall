# Changelog

All notable changes to CloudAll are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Nothing yet.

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

[Unreleased]: https://github.com/mahmadmujtaba/cloudall/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/mahmadmujtaba/cloudall/releases/tag/v0.1.0
