# ADR 0012: DMS adapter uses a completion barrier, serialized queue, and shared singleton

- Status: Accepted
- Date: 2026-12-21
- Amends: ADR 0007, ADR 0008

## Context

The first DMS widget embedded `Process` calls directly. Both the session list
and the app selector stayed empty even though `tsm --json list` and
`tsm --json apps` worked from a terminal and DMS had `tsm`, `PATH`, and
`MANGO_INSTANCE_SIGNATURE` available.

Root cause: `Process.onExited` fired before `StdioCollector.streamFinished`, so
the plugin read empty stdout, `JSON.parse` failed, and the list was silently
replaced with `[]`. Exit code 0 hid the failure. Additional weaknesses: a
`busy` flag dropped concurrent refresh requests, nothing refreshed when the
popout opened, errors were rendered as empty states, and all state lived in the
widget component (duplicated per bar/dock instance).

## Decision

- Move all `tsm` interaction into a shared `TsmClient` singleton
  (`dms-plugin/qmldir` + `TsmClient.qml`, imported with `import "."`), like
  `TaskStore` in DMS-plugin-desktop-task. Bar and dock instances share lists,
  selection, busy state, and the queue.
- Command completion requires three signals: process exit, stdout collector
  `streamFinished`, and stderr collector `streamFinished`. Result handling runs
  only after all three fired; state is snapshotted before any handler runs so
  callbacks cannot re-enter a half-finished command.
- Commands run through a FIFO queue with one active process. Pending `list` and
  `apps` queries are coalesced; mutations, restore, and save are never dropped.
- Timeouts: version probe 5 s, list/apps/save/rename/delete 10 s, restore has no
  adapter-side timeout because it waits for windows. Timeout stops the process
  and reports a timed-out error.
- The version probe runs through `/bin/sh` (`command -v "$1"` + `exec "$1"
  --version`) so a wrong binary fails immediately with "Command not found"
  instead of hanging until timeout. A failed probe drops queued read requests
  and surfaces one error banner with Retry. Changing the configured path
  cancels an active read-only command and re-probes.
- Result handling keeps explicit states per view (`loading`, `loaded`, `error`)
  and an operation status (`lastOperation`) with message and detail lines. A
  restore report with exit code 1 (partial failure) is still parsed and shown
  with failed entries.
- Save passes exact window ids via `tsm save --include-window-id`, added to the
  CLI using `capture_session_windows`. The selector is keyed by window id, so
  multiple windows of the same app can be chosen individually.
- `interactionActive` (PluginComponent) triggers a refresh whenever the popout
  opens; tab switches, scope changes, mutation success, and Retry also refresh.
- `SessionWidget.qml` becomes a thin UI over `TsmClient`: error banner, loading
  and empty states, checkboxes bound to the shared selection, inline
  rename/delete confirmation, and status detail for restore failures.
- `Makefile install` copies `qmldir` and `TsmClient.qml` as well, then reloads
  via DMS IPC (`plugin-scan rescan tilingSessionManager`).

## Consequences

- The adapter can be exercised outside DMS with a small `quickshell -p`
  harness: `TsmClient` only needs `Quickshell`/`Quickshell.Io`, not DMS widget
  types.
- Empty lists are only shown after a successful empty response; failures show
  the command, exit code, and stderr first line.
- One in-flight command keeps window ids stable between `apps` and `save`, and
  avoids interleaved stdout collectors.
- Multiple bar/dock instances no longer duplicate polling or processes.
