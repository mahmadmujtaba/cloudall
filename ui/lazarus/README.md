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
├── cloudall.lpi          # Lazarus project file
├── cloudall.lpr          # program entry
└── src/
    ├── ipc/
    │   └── cloudallipcclient.pas   # IPC reader thread, JSON-RPC handshake, reconnect
    ├── forms/
    │   └── cloudallmainform.pas     # main window + tray (built in code, no .lfm)
    └── model/
        └── cloudallstatusmodel.pas # status snapshot, connection state, formatting
```

## What is implemented (first slice)

- Connect to the daemon socket (`$XDG_RUNTIME_DIR/cloudall/syncd.sock`, fallback
  `~/.local/share/cloudall/syncd.sock`).
- `initialize` handshake with `protocol_version` and client info.
- Periodic `status.get` polling and push-event capture into an event queue.
- Reconnect with exponential backoff when the daemon is absent or drops.
- Main window showing connection/daemon status and recent events, with a
  "Refresh now" action.
- Tray icon with Open/Quit; closing the window hides to tray and leaves the
  daemon running.

Not yet implemented: Windows named-pipe transport, setup wizard, conflict
center, settings, logs form, notification prompts for `auth.required` /
`conflict.detected` / `delete.hold`, and coalesced `progress.tick` rendering
(the event queue already carries them).

## Threading rules (see technical design §10.1)

1. No IPC or file I/O on the main UI thread.
2. The IPC reader thread parses frames and publishes a snapshot plus an event
   queue; it never touches LCL objects directly.
3. The UI drains updates on a 250 ms timer (4 Hz), which coalesces bursts.
4. On socket loss the reader reconnects with jittered backoff and resyncs with
   `initialize` + `status.get`.

## Build

```sh
lazbuild ui/lazarus/cloudall.lpi
```

The `.lpi` assumes Lazarus 2.x/3.x and Linux x86_64; open the project in
Lazarus on another host to regenerate platform-specific build options.

## Status

Early scaffold: the shell, IPC client, status view model, and tray are in
place; the form units for wizard, conflicts, settings, and logs come next.
