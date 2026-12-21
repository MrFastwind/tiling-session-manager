# ADR 0005: Restore by spawning and matching, with target remapping

- Status: Accepted
- Date: 2026-12-21

## Context

Windows do not keep their ids across app restarts. Restored sessions must also
be placeable onto a different workspace/tag or monitor than the saved one.

## Decision

- Restore works in three phases: build a plan, execute it, report per entry.
- Plan phase:
  - Combine session rules followed by global rules; mode comes from the session
    override or the global config.
  - Evaluate every entry: excluded entries are skipped, `skip` entries are not
    launched, missing launch commands or invalid targets become failed entries.
  - `--to-current-workspace` overrides workspace and monitor for every entry
    with the focused workspace/tag and focused monitor from the snapshot; it
    cannot be combined with other target flags.
  - Otherwise compute target workspace per entry: rule override, else saved workspace,
    then `--map-ws from=to` mappings (first match wins), then `--to-workspace N`
    numeric shift when no explicit mapping/override applied. The shift maps the
    smallest saved numeric workspace/tag to `N`; all others move by the same
    delta. `--to-workspace` with only named workspaces is an error.
  - Compute target monitor: rule override, else saved monitor, then
    `--map-monitor from=to`, then `--to-monitor M`.
  - Validate monitor and workspace without changing compositor state, so
    `--dry-run` is side-effect free.
- Execution phase:
  - Ensure target workspaces exist (niri named workspaces are created by
    focusing them once).
  - Spawn each entry detached (`setsid`) with argv and cwd (rule overrides
    support `{cwd}` expansion). Optional `--reuse-existing` matches an existing
    window with the same app id instead.
  - Poll the compositor until a window not present before the spawn appears
    with the same app id (case-insensitive). Among several candidates, exact or
    overlapping title wins, then lowest window id.
  - Place the matched window via `Backend::place`.
- Already-running apps: single-instance apps (Telegram, Discord, Firefox
  remote launch, etc.) forward their argv to the running process and exit
  without opening a new window. Restore keeps the spawned child handle and
  polls it; if it exits and a matching window existed before restore started,
  the wait is shortened to a 1500 ms grace period. If no new window appears by
  then, or at the normal timeout, an unused pre-existing window with the same
  app id is reused and moved to the target (`status: reused`). Windows spawned
  during this restore are never reused, and each pre-existing window can be
  reused only once. With no existing candidate the entry still fails with
  "window did not appear".
- Error handling: the first failed plan entry aborts restore before any launch
  unless `--continue-on-error` is set. During execution, a spawn, timeout,
  placement, or ensure-workspace failure is recorded; without
  `--continue-on-error` it stops the loop. The CLI exits with status 1 when any
  entry failed, even in `--json` mode.
- `--dry-run` returns the same report shape with `status: planned` and performs
  no spawns or placement calls.

## Consequences

- Restore is observable and testable as a pure plan plus a sequence of backend
  calls; the mock backend asserts both.
- Per-entry `order` is preserved for backends with `reorder`; niri uses the
  saved `column` for `MoveColumnToIndex`. Backends without ordering support
  ignore it.
- Floating geometry is dropped when a window is moved to a different monitor
  because saved coordinates belong to the old monitor.
- Sequential spawn-and-wait is slower than spawning everything at once but
  gives deterministic window matching for identical apps.
