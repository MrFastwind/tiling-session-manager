# ADR 0009: niri mapping — workspaces, columns, direct socket IPC

- Status: Accepted
- Date: 2026-12-21

## Context

niri exposes workspaces with both a per-output index and an optional name,
windows in 1-based column/tile positions, and floating windows with positions.
Its IPC is a Unix socket with one JSON request/reply per connection.

## Decision

- Connect directly to `$NIRI_SOCKET`; each request opens a connection, writes
  one JSON value plus newline, reads the reply, and maps `{"Ok": ...}` /
  `{"Err": ...}`.
- Queries used: `"Outputs"`, `"Workspaces"`, `"Windows"`.
- Workspace identity:
  - Named workspace -> `WorkspaceId { kind: workspace, value: name }`.
  - Unnamed workspace -> `WorkspaceId { kind: index, value: idx }`.
  - Window placement references niri workspaces as `{"Name": name}` or
    `{"Index": n}`. niri has no tags, so tag targets are rejected.
- Capture:
  - `column` = first element of `layout.pos_in_scrolling_layout` (1-based).
  - `order` = tile index within the column, normalized to sequential order.
  - Floating windows save `geometry` from `tile_pos_in_workspace_view` and
    `window_size` (rounded to logical pixels).
  - niri's window JSON does not expose a fullscreen flag, so niri captures are
    always `tiled` or `floating`.
- Placement actions:
  - Move to monitor first if needed: `MoveWindowToMonitor { id, output }`.
  - Move to workspace: `MoveWindowToWorkspace { window_id, reference, focus: false }`.
  - State: `MoveWindowToFloating` / `MoveWindowToTiling` /
    `SetWindowFullscreen` by window id.
  - Reorder: `FocusWindow { id }` then `MoveColumnToIndex { index, focus: false }`.
  - Named workspaces that do not exist are created by `FocusWorkspace` once.
- Capabilities: `columns: true`, `reorder: true`, `named_workspaces: true`,
  `floating_geometry: false` (positioning floating windows by absolute
  coordinates is not implemented; `MoveFloatingWindow` is relative).

## Consequences

- Column order survives restore on niri; floating position is best effort and
  currently not restored.
- Named workspace targets work across sessions and outputs; positional targets
  need `--monitor` when saving from multi-monitor setups.
- niri protocol changes show up as parse errors in `snapshot()`, covered by
  fixture tests.
