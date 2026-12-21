# ADR 0010: MangoWM mapping — per-monitor tags, mmsg JSON and dispatch

- Status: Accepted
- Date: 2026-12-21

## Context

MangoWM (a dwl fork) uses numbered tags per monitor (`tag_num`, default 9),
each monitor has an active tagset, and clients carry a `tags` bitmask. IPC goes
through `mmsg` using `$MANGO_INSTANCE_SIGNATURE`.

## Decision

- Use the `mmsg` executable:
  - Snapshot: `mmsg get all-monitors`, `mmsg get all-tags`,
    `mmsg get all-clients`. All three return compact JSON.
  - Placement: `mmsg dispatch ... client,<id>`.
- Workspace identity is `WorkspaceId { kind: tag, value: "<1-based index>" }`.
  Bare numeric targets and `tag:N` are accepted; named/index/workspace targets
  are rejected.
- Snapshot mapping:
  - Monitors: `active: true` is the focused output.
  - Tags: `is_active` from `all-tags`; a workspace is `focused` only on the
    focused monitor.
  - Clients: `appid`, `title`, `pid`, `monitor`, first positive entry of
    `tags`, `x/y/width/height`, `is_floating`, `is_fullscreen`, `is_focused`.
    Clients with no regular tag (scratchpad/special) are skipped.
- Placement:
  - Move to tag and monitor in one call:
    `dispatch tagcrossmon,<tag>,<monitor> client,<id>`. The monitor spec is the
    exact monitor name (mango treats specs without `:` as a name regex; names
    like `DVI-D-1` match themselves).
  - Floating state: `togglefloating` only when saved and current states differ
    (skipped when fullscreen).
  - Fullscreen state: `togglefullscreen` when it differs.
  - Floating geometry: `movewin,<x>,<y>` then `resizewin,<w>,<h>` (absolute
    values without a `+`/`-` prefix on floating windows).
  - Target tags are validated against the monitor's tag count before any
    action.
- Capabilities: `floating_geometry: true`, `columns: false`, `reorder: false`,
  `named_workspaces: false`.

## Consequences

- Restore preserves tag, monitor, floating state, fullscreen state, and floating
  geometry on MangoWM. Tiling order within a tag follows launch order; the
  master/stack sequence is not replayed because mango has no id-targeted
  reorder dispatch that is safe across layouts.
- `mmsg` must be installed and `MANGO_INSTANCE_SIGNATURE` set in the
  environment. `tsm` inherits it from the compositor session; DMS launched with
  the session inherits it too. A binary launched outside the session needs the
  variable exported explicitly.
- MangoWM accepts only tags that exist on the monitor, so `--to-workspace` may
  fail for values above `tag_num`.
