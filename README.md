# CloudAll

**Version 0.1.0** — see [CHANGELOG.md](CHANGELOG.md)

A cross-platform bidirectional cloud and network storage synchronization engine.

- **`cloudalld`** — headless Rust sync daemon (networking, provider adapters, watchers,
  3-way merge, SQLite WAL state, resumable transfers, keyring, IPC server).
- **`cloudall`** — Rust CLI over the same local IPC channel.
- **`cloudall-gui`** — Rust `egui`/`eframe` desktop dashboard (demo; thin client over IPC).

Supported backends: Google Drive, OneDrive / Microsoft 365, S3-compatible, SFTP/SSH,
SMB/Samba, WebDAV, FTP/FTPS.

## Documentation

- [Full product & technical specification](docs/cloudall_full_specification.md)
- [Technical design document](docs/TECHNICAL_DESIGN.md)

## Repository layout

```text
crates/
  cloudall-core/       # model, 3-way merge, SQLite state, outbox, filters, hashing
  cloudall-providers/  # CloudProvider trait + adapter stubs (gdrive, onedrive, s3, ...)
  cloudalld/           # daemon binary
  cloudall/            # CLI binary
  cloudall-gui/        # egui / eframe desktop GUI (demo)
proto/                 # versioned JSON-RPC schema for local IPC
tests/                 # shared fixtures and fault-injection scenarios
docs/                  # specification and design documents
scripts/               # build/packaging helper scripts (driven by VERSION)
packaging/             # OS integration assets (systemd user unit)
.github/workflows/     # CI and release automation
VERSION                # current semantic version (source of truth for releases)
CHANGELOG.md           # release history (Keep a Changelog)
```

## Build

```sh
cargo build --workspace
cargo test --workspace
cargo run -p cloudall-gui      # run the GUI demo
```

Requires Rust (stable) only; the GUI is pure Rust (`egui`/`eframe`).

## Status

Early scaffolding — see §7 of the specification for the feature tracker and §8 for
milestones. The GUI is currently an `egui`/`eframe` demo dashboard with simulated
data; daemon IPC wiring and real sync behavior land per milestone.

## Versioning

CloudAll follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
(`MAJOR.MINOR.PATCH`):

- **MAJOR** — incompatible changes to stored data, the IPC protocol, or user-facing
  behavior requiring migration.
- **MINOR** — new features and providers, backward compatible.
- **PATCH** — backward-compatible bug fixes and security patches.

The current version is recorded in [`VERSION`](VERSION), the workspace `Cargo.toml`,
and each release entry in [`CHANGELOG.md`](CHANGELOG.md). All components (daemon, CLI,
GUI) share one product version; the IPC `protocol_version` is versioned separately.

## Packaging & Releases

Release binaries are built with `cargo build --workspace --release --locked`, then
packaged by scripts that read the version from `VERSION`:

| Script | Output | Requires |
| :--- | :--- | :--- |
| `scripts/build-deb.sh` | `dist/cloudall_<version>_<arch>.deb` | `dpkg-deb` |
| `scripts/build-rpm.sh` | `dist/cloudall-<version>-<release>.<arch>.rpm` | `rpmbuild` |
| `scripts/build-macos.sh` | `dist/cloudall-<version>-macos-<arch>.tar.gz` (+ `.dmg` on macOS) | `tar`, `hdiutil` (optional) |
| `scripts/build-windows.ps1` | `dist/cloudall-<version>-windows-<arch>.zip` | PowerShell |

Every merge to `master` triggers `.github/workflows/release.yml`. If the version in
`VERSION` has no release yet, the workflow creates the matching `vX.Y.Z` tag and
publishes all platform packages to GitHub Releases with notes taken from
`CHANGELOG.md`; otherwise it skips publishing. To cut a release, bump `VERSION` and
add a `CHANGELOG.md` section in the PR.

## License

[MIT](LICENSE)
