# CloudAll — Lazarus / Free Pascal GUI

Thin native desktop client (`TTrayIcon` and settings forms) that talks to
`cloudalld` over the local IPC channel (NDJSON JSON-RPC 2.0). Closing the GUI
never stops the daemon.

## Requirements

- Lazarus + Free Pascal with the LCL (GTK2/Qt on Linux, Cocoa on macOS,
  Win32/Win64 on Windows).
- `lazbuild` for CI builds. Toolchain version is pinned in CI.

## Layout

```text
ui/lazarus/
├── cloudall.lpr          # program entry (scaffold)
├── cloudall.lpi          # Lazarus project file (create/open in Lazarus)
└── src/
    ├── ipc/              # IPC client thread, NDJSON parser, event queue
    ├── forms/            # tray, main, setup wizard, conflict center, settings, logs
    └── model/            # view models, progress coalescer, conflict list model
```

## Threading rules (see technical design §10.1)

1. No IPC or file I/O on the main UI thread.
2. The IPC reader thread parses frames and marshals updates via
   `TThread.Queue`; it never touches LCL objects directly.
3. `progress.tick` is coalesced in a thread-safe map and drained at 4–10 Hz.
4. On socket loss the reader reconnects with jittered backoff and resyncs with
   `initialize` + `status.get` + `conflicts.list`.

## Project setup

The `.lpi` is generated when the project is first opened in Lazarus. Add
`src/ipc`, `src/forms`, and `src/model` to the project unit search path and
keep the output directory under `lib/` (ignored by Git).

## Status

Scaffold only: program entry and a placeholder main form exist; no IPC or
syncing behavior is implemented yet.
