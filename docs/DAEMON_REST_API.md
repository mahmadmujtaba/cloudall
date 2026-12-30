# Daemon REST API

`cloudalld` exposes a local HTTP REST API (JSON) instead of the JSON-RPC socket
originally sketched in `TECHNICAL_DESIGN.md` §8. The desktop GUI embeds the
daemon in the same process and talks to it over `http://127.0.0.1:<port>`.

Default listen address: `127.0.0.1:47890` (config `daemon.listen`, overridable
with `CLOUDALL_API_ADDR`). The GUI embeds the daemon on an ephemeral loopback
port (`127.0.0.1:0`).

## Endpoints

| Method | Path | Body / Query | Description |
| :--- | :--- | :--- | :--- |
| GET | `/health` | — | Service/version/pid/API version |
| GET | `/api/v1/status` | — | Overall state, pair statuses, counts, totals |
| GET | `/api/v1/remotes` | — | List configured remotes |
| POST | `/api/v1/remotes` | `{id?, kind, display_name?, account?, endpoint?, options?}` | Add a remote (mock backend today) |
| DELETE | `/api/v1/remotes/{id}` | — | Remove a remote (refused if pairs reference it) |
| POST | `/api/v1/remotes/{id}/auth/start` | `{}` | Start Google OAuth PKCE loopback flow; returns `flow_id`, `auth_url`, `redirect_uri` |
| GET | `/api/v1/auth/{flow_id}` | — | Auth flow status (`pending` / `completed` / `failed`) |
| DELETE | `/api/v1/remotes/{id}/auth` | — | Delete stored Google Drive tokens |
| GET | `/api/v1/pairs` | — | List configured pairs and status |
| POST | `/api/v1/pairs` | `{id?, remote, remote_root?, local_root, mode?, conflict_policy?, ignore_file?}` | Add a sync pair |
| DELETE | `/api/v1/pairs/{id}` | — | Remove a sync pair |
| POST | `/api/v1/sync/now` | `{pair_id?}` | Run a reconciliation cycle now |
| POST | `/api/v1/sync/pause` | `{scope: all\|pair\|remote, id?, duration_s?}` | Pause syncing |
| POST | `/api/v1/sync/resume` | `{scope, id?}` | Resume syncing |
| GET | `/api/v1/events` | `?since=<seq>` | Recent daemon events (`item.synced`, `status.changed`, …) |
| POST | `/api/v1/shutdown` | — | Graceful shutdown |

Errors use HTTP status codes with `{ "error": "message" }` bodies.

## Example

```sh
BASE=http://127.0.0.1:47890

curl -s $BASE/health

curl -s -X POST $BASE/api/v1/remotes \
  -H 'content-type: application/json' \
  -d '{"id":"gd","kind":"gdrive","display_name":"Google Drive"}'

curl -s -X POST $BASE/api/v1/pairs \
  -H 'content-type: application/json' \
  -d '{"remote":"gd","remote_root":"/CloudAll/Docs","local_root":"/tmp/docs"}'

curl -s -X POST $BASE/api/v1/sync/now \
  -H 'content-type: application/json' -d '{}'
```

## Google Drive

In the desktop app the user simply clicks **Sign in with Google** in the sidebar:
the GUI creates the remote, starts the flow, opens the system default browser
for Google consent, polls the flow status, and updates the account list when
consent completes. The REST calls below are internal between the GUI and the
embedded daemon.

The CloudAll app's OAuth Desktop client ID (and optional secret) must be
configured via `CLOUDALL_GDRIVE_CLIENT_ID` / `CLOUDALL_GDRIVE_CLIENT_SECRET` at
runtime or build time, or via `options.client_id` / `options.client_secret` on
the remote. End users never see or enter REST endpoints.

`gdrive` remotes use the real Google Drive REST API (`cloudall-providers::gdrive`):

- Create an OAuth **Desktop app** client in Google Cloud Console (enable the
  Google Drive API) and add a remote with its credentials:

```sh
curl -s -X POST $BASE/api/v1/remotes -H 'content-type: application/json' -d '{
  "id": "gd",
  "kind": "gdrive",
  "display_name": "Google Drive",
  "options": {
    "client_id": "YOUR_CLIENT_ID.apps.googleusercontent.com",
    "client_secret": "YOUR_CLIENT_SECRET"
  }
}'

curl -s -X POST $BASE/api/v1/remotes/gd/auth/start \
  -H 'content-type: application/json' -d '{}'
# open the returned auth_url in a browser, then poll:
curl -s $BASE/api/v1/auth/<flow_id>
```

- `CLOUDALL_GDRIVE_CLIENT_ID` / `CLOUDALL_GDRIVE_CLIENT_SECRET` can be used
  instead of storing them in the remote options.
- OAuth uses PKCE S256 with a one-shot loopback callback on
  `http://127.0.0.1:<port>/oauth2/callback` (port ephemeral unless
  `options.redirect_port` is set). Tokens are stored through the OS keyring
  when available, falling back to a `0600` file in the data directory
  (portable/`CLOUDALL_HOME` setups).
- Provider operations: `probe` (`about`), recursive `scan` (`files.list`),
  resumable uploads (`files.create`/`files.update` + session `PUT`), downloads
  (`files.get?alt=media`), folder creation, and trash-based delete
  (`files.update` `trashed=true`). MD5 checksums are used for change detection;
  Google Docs/Sheets/Slides are skipped until export rules are configured.
- Access tokens refresh automatically through `oauth2.googleapis.com/token`.
- Non-GDrive remotes still use the filesystem-backed `MockProvider` under
  `<data>/remotes/<remote-id>/`.

## Current implementation status

- Per-pair base state is persisted in SQLite (`<data>/pairs/<pair-id>.db`) and
  control state in `<data>/state.db`.
- Supported operations: create/update/delete files, bidirectional sync, remote
  deletes moved to `<data>/trash/<pair-id>/`, and keep-both content conflict
  copies.
- Next: Google Drive delta (`changes.list`) feeds, Shared Drives root
  discovery, Google Workspace export rules, OneDrive adapter, mirror modes,
  and UI wiring to the REST API.
