# ADR 0007: DMS plugin is a thin client over `tsm --json`

- Status: Accepted (implementation details amended by ADR 0012)
- Date: 2026-12-21

## Context

The DankMaterialShell plugin needs session lists, running-window app selection,
and restore/rename/delete actions. Reimplementing compositor access in QML
would duplicate Rust logic and tie the plugin to niri/mango specifics.

## Decision

- The plugin only executes the `tsm` binary and parses JSON:
  - `tsm list --json` for the session list.
  - `tsm apps --json` (optionally `--all`) for the app selector. Each item
    contains window id, app id, title, monitor, workspace, state, and whether
    global rules include it.
  - `tsm save <name> --force --include-app <id>... [--all]` with selected app
    ids.
  - `tsm restore <name> --json [--to-workspace N]`.
  - `tsm rename`, `tsm delete --yes`.
- The binary path is configurable in plugin settings (default `tsm`) so users
  can point at `~/.local/bin/tsm` when the bar process has a minimal PATH.
- The plugin treats a nonzero exit from `restore` as reportable partial failure
  and still parses the JSON report to show restored/skipped/failed counts.
- No daemon or background polling: commands run when the user opens the popout
  or clicks an action, and the list refreshes after each mutation.

## Consequences

- All compositor and file logic stays in one tested Rust code base.
- The QML side is small and can be revised for DMS API changes without touching
  session semantics.
- The plugin requires `tsm` installed and executable; `plugin.json` lists it as
  a dependency.
