# ADR 0004: Full layout snapshot, default scope, launch metadata from /proc

- Status: Accepted
- Date: 2026-12-21

## Context

Restoring a session should recreate the apps the user had open where they were,
not only the set of app ids. Different windows of the same app (multiple
terminals, browser windows) are distinct entries.

## Decision

- A session stores one `WindowEntry` per window:
  - `app_id` (compositor app id/class), optional `title`, optional `exe`.
  - `launch` argv and `cwd` read from `/proc/<pid>/cmdline`, `/proc/<pid>/exe`,
    `/proc/<pid>/cwd`. Windows without a pid keep an empty launch list and fail
    with "no launch command" on restore unless a rule overrides `command`.
  - `monitor`, `workspace` (`tag:N`, `index:N`, or `workspace:NAME`).
  - optional `geometry` (saved for floating/fullscreen windows only).
  - `state`: `tiled`, `floating`, or `fullscreen`.
  - `order` and optional `column` (niri column index, 1-based), plus `focused`.
- Chromium/Electron apps overwrite `/proc/<pid>/cmdline` with a single process
  title string. When that string starts with the executable path, capture
  splits it on whitespace back into argv.
- Default capture scope is the focused workspace/tag on the focused monitor.
  Flags widen it: `--all`, `--monitor <name>`, `--workspace <target>` (plus
  `--monitor` to disambiguate niri workspace indices), and one-shot
  `--include-app` / `--exclude-app` lists.
- Global rules are applied at capture time for inclusion/exclusion. Command and
  target overrides are re-evaluated at restore time so editing rules changes
  existing sessions too.

## Consequences

- Sessions are self-describing snapshots, not references to live windows.
- Launch argv is best-effort: wrapper scripts, Flatpak, and apps that alter
  argv need a rule with an explicit `command`.
- Titles are hints for matching, never required (titles change between saves
  and restores).
