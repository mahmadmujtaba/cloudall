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

## Current implementation status

- Remotes currently use a filesystem-backed `MockProvider` under
  `<data>/remotes/<remote-id>/` so the REST API and sync engine can be exercised
  end-to-end before Google Drive/OneDrive adapters land.
- Per-pair base state is persisted in SQLite (`<data>/pairs/<pair-id>.db`) and
  control state in `<data>/state.db`.
- Supported operations: create/update/delete files, bidirectional sync, remote
  deletes moved to `<data>/trash/<pair-id>/`, and keep-both content conflict
  copies. Delta feeds, resumable uploads, mirror modes, and real provider REST
  clients are next.
