# ADR 0003: Compositor backend trait with declared capabilities

- Status: Accepted
- Date: 2026-12-21

## Context

niri and MangoWM model workspaces differently: niri has positional and named
workspaces with columns; MangoWM has per-monitor tags with master/stack
layouts. More compositors should be addable. Forcing one model onto both would
either lose layout details or make unsupported assumptions.

## Decision

- Define a `Backend` trait in `src/backend/mod.rs`:
  - `snapshot()` returns outputs, workspaces/tags, and windows in a neutral
    model (`Monitor`, `WorkspaceId`, `WindowInfo`).
  - `resolve_workspace(input)` maps user target strings to backend workspaces.
  - `validate_workspace()` checks targets without side effects (used by
    `--dry-run`).
  - `ensure_workspace()` creates a named workspace when needed.
  - `place(window, placement)` moves an open window to its target workspace,
    monitor, state, and column/geometry where supported.
  - `spawn_detached()` launches apps from `tsm`, not through the compositor,
    so cwd and argv overrides survive.
- Each backend declares `Capabilities`: `columns`, `floating_geometry`,
  `named_workspaces`, `reorder`.
- Restore degrades explicitly when a capability is missing: fields are kept in
  the session file, placement skips what the backend cannot express, and the
  feature is documented per backend.
- Backend selection order: `--backend` flag, then `NIRI_SOCKET`, then
  `MANGO_INSTANCE_SIGNATURE`. `mock` exists for tests and dry runs.
- niri talks directly to `$NIRI_SOCKET` with newline-delimited JSON. MangoWM
  uses the `mmsg` helper (`get` JSON plus `dispatch`), which owns the mango
  socket protocol.

## Consequences

- New compositors implement one trait and one capability block.
- Window matching during restore uses polling on `snapshot()`. It works
  uniformly for all backends without writing two event-stream parsers; the
  poll interval is 100 ms with a configurable timeout.
- Internal niri IPC types are intentionally not taken from the `niri-ipc`
  crate, so version skew between the crate and a newer compositor release
  cannot break deserialization. Fixtures pin the protocol shape instead.
