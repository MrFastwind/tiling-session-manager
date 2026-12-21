# tiling-session-manager

Save, restore, rename, and delete window sessions across niri and MangoWM.
Captures app layout per workspace/tag and monitor, applies global or
per-session filter rules, and restores layouts onto the same or a different
workspace/tag. Includes a CLI (`tsm`), a terminal UI, and a DankMaterialShell
plugin.

## Features

- **Sessions CRUD**: save, list, show, restore, rename, delete. One TOML file per
  session in the config directory.
- **Layout snapshot**: app id/class, title, launch argv and cwd (from `/proc`),
  monitor, workspace/tag, floating/fullscreen state, floating geometry, column
  order where supported.
- **Scoped capture**: focused workspace/tag on the focused monitor by default;
  `--all`, `--monitor`, `--workspace`, plus one-shot include/exclude app lists.
- **Filter rules**: global rules in `config.toml`, per-session rules in the
  session file. First match wins; session rules run before global rules.
- **Restore anywhere**: same workspace by default, or remap with
  `--to-workspace`, `--map-ws`, `--to-monitor`, `--map-monitor`. `--dry-run`
  shows the plan without side effects.
- **Compositor backends**: niri (direct socket IPC), MangoWM (`mmsg`), and a
  mock backend for tests. Backend trait is open for other compositors.
- **Terminal UI**: session list and app selector for saving.
- **DMS plugin**: bar/dock widget whose popout lists sessions (restore, rename,
  delete) and provides an app selector when saving.

## Requirements

- Rust toolchain with Cargo (edition 2021).
- niri: `NIRI_SOCKET` set in the environment (niri sets it itself).
- MangoWM: `mmsg` in `PATH` and `MANGO_INSTANCE_SIGNATURE` set.
- DMS plugin: DankMaterialShell >= 1.2.0.

## Build and install

```sh
cargo build --release
# install binary to ~/.local/bin/tsm and plugin to DMS plugins dir
make install
```

Makefile variables: `PREFIX` (default `~/.local`), `BIN_DIR`
(`$(PREFIX)/bin`), `DMS_PLUGIN_DIR` (default
`~/.config/DankMaterialShell/plugins/tilingSessionManager`).

`make install` also reloads the installed plugin through DMS IPC. Use
`make install-plugin` to update only the DMS plugin files and reload them, or
`make refresh` alone to reload without reinstalling.

Enable the "Tiling Session Manager" widget in DankMaterialShell and place it on
a bar or dock. Configure the `tsm` binary path in plugin settings if it is not
in the shell's `PATH`.

## Quick start

```sh
tsm config init                         # writes ~/.config/tiling-session-manager/config.toml
tsm apps                                # windows in current workspace/tag and monitor
tsm save work                           # save current workspace/tag on focused monitor
tsm list
tsm restore work --dry-run              # show placement plan
tsm restore work
tsm restore work --to-workspace 5       # shift saved workspaces/tags so the lowest becomes 5
tsm rename work work-main
tsm delete work-main --yes
tsm tui
```

Global flags: `--config-dir <path>`, `--backend auto|niri|mango|mock`, `--json`.
The config directory defaults to `$XDG_CONFIG_HOME/tiling-session-manager`
(`~/.config/tiling-session-manager`), or `TSM_CONFIG_DIR` if set.

## CLI reference

| Command | Purpose |
| --- | --- |
| `tsm save <name> [--all] [--workspace <w>] [--monitor <m>] [--include-app <id>]... [--exclude-app <id>]... [--include-window-id <id>]... [--force]` | Capture windows as a session. Default scope: current workspace/tag on focused monitor. `--include-window-id` selects exact windows from `tsm apps --json`. |
| `tsm list` | List sessions (text or `--json`). |
| `tsm show <name>` | Show session entries. |
| `tsm restore <name> [--to-current-workspace] [--to-workspace N] [--map-ws from=to]... [--to-monitor M] [--map-monitor from=to]... [--dry-run] [--continue-on-error] [--timeout-ms N] [--reuse-existing]` | Launch and place windows. Exits 1 if any entry failed. |
| `tsm rename <old> <new>` | Rename a session file. |
| `tsm delete <name> [--yes]` | Delete a session. Prompts on a terminal without `--yes`. |
| `tsm apps [--all] [--workspace <w>] [--monitor <m>]` | List windows for a session selector, with `included` flag from global rules. |
| `tsm rules test --app-id <a> --title <t> --exe <e> --workspace <w> --monitor <m> [--session <name>]` | Explain which rule matches. |
| `tsm config path\|validate\|init` | Config helpers. |
| `tsm backend list\|current` | Backend availability and active backend capabilities. |
| `tsm tui` | Interactive terminal UI. |
| `tsm current` | Print the active backend name. |

### Restoring onto a different workspace/tag or monitor

- `--to-current-workspace` restores every window into the currently focused
  workspace/tag on the focused monitor, ignoring saved workspace/tag, saved
  monitor, and rule workspace/monitor overrides. Cannot be combined with
  `--to-workspace`, `--map-ws`, `--to-monitor` or `--map-monitor`.
- `--to-workspace N` shifts every numeric workspace/tag so the smallest saved
  one lands on `N`; others keep their relative offset. Named niri workspaces
  are left alone; if the session has only named workspaces this flag errors.
- `--map-ws from=to` remaps one workspace/tag. `from` can be
  `tag:1`, `index:2`, `workspace:name`, or the raw saved value. First matching
  mapping wins and disables the numeric shift for that entry.
- `--to-monitor M` sends all windows to monitor `M`.
- `--map-monitor from=to` remaps a specific saved monitor.
- Rule overrides (`workspace`, `monitor`) apply before CLI mappings.
- `--reuse-existing` places an already-open window with the same app id instead
  of launching a new one. Without the flag, restore still handles
  single-instance apps (Telegram, Discord, etc.): if the launched process exits
  and no new window appears, an existing unused window with the same app id is
  moved to the target and reported as `reused`.

### TUI keys

- List: `j`/`k` or arrows move, `r` restore, `s` save, `n` rename, `d` delete,
  `q`/`Esc` quit.
- Save app selector: lists all windows grouped by workspace (current workspace
  first). `j`/`k` or arrows move, `Space` toggle, `Enter` save, `Esc` cancel.
  The terminal running the TUI starts deselected.

## Config and rules

`~/.config/tiling-session-manager/config.toml`:

```toml
schema_version = 1
rules_mode = "exclude"          # "exclude" | "allowlist"
restore_timeout_ms = 8000

[[rules]]
name = "No Telegram"
action = "exclude"
match_app_id = "org.telegram.desktop"

[[rules]]
name = "Alacritty needs cwd"
action = "restart"
match_app_id = "Alacritty"
command = ["alacritty", "--working-directory", "{cwd}"]

[[rules]]
name = "Docs on reading workspace"
action = "restart"
match_app_id = "vivaldi*"
workspace = "workspace:reading"
monitor = "DVI-D-1"
```

Rule fields:

- Match (all present fields must match):
  - `match_app_id`, `match_title`, `match_exe`, `match_workspace`,
    `match_monitor`.
  - Values are case-insensitive globs (`*`, `?`) matching the whole value, or
    `re:<regex>` for raw regular expressions. `match_workspace` matches the
    workspace value without `tag:`/`index:`.
- `action` (default `restart`):
  - `exclude`: drop at capture and skip at restore.
  - `include`: include even in allowlist mode.
  - `restart`: include and relaunch.
  - `skip`: keep in the session file, do not launch on restore.
- Overrides used on restore:
  - `command = ["argv", ...]`; `{cwd}` expands to the entry cwd or rule `cwd`.
  - `cwd = "/path"`.
  - `workspace = "2" | "workspace:name" | "index:3" | "tag:4"`.
  - `monitor = "DVI-D-1"`.

Per-session rules live in `sessions/<name>.toml` as top-level `rules = [...]`
or `[[rules]]` blocks plus optional `rules_mode`. Session rules are evaluated
before global rules.

## Session files

`~/.config/tiling-session-manager/sessions/<name>.toml`:

```toml
schema_version = 1
name = "work"
saved_at = 1797854029
backend = "mango"

[scope]
kind = "current"

[[windows]]
app_id = "vivaldi-stable"
title = "Issues - Vivaldi"
exe = "/opt/vivaldi/vivaldi-bin"
launch = ["/opt/vivaldi/vivaldi-bin", "--password-store=kwallet6"]
cwd = "/home/user"
monitor = "DVI-D-1"
state = "tiled"
order = 0
focused = false

[windows.workspace]
kind = "tag"
value = "1"
```

Workspace kinds: `tag` (MangoWM), `workspace` (named niri workspace), `index`
(positional niri workspace). Launch argv and cwd come from `/proc/<pid>`.
Chromium/Electron process-title cmdlines are split back into argv when the
single string starts with the executable path. Wrappers, Flatpak, and apps that
rewrite argv need a rule with an explicit `command`.

## Backends

| Backend | Selector | Workspaces | Columns | Reorder | Floating geometry |
| --- | --- | --- | --- | --- | --- |
| niri | `NIRI_SOCKET` direct JSON IPC | named + index | yes | yes | no (position not restored) |
| mango | `mmsg` JSON + dispatch | tags 1..N per monitor | no | no | yes |
| mock | in-memory, tests/dry runs | index/workspace or tag | yes | yes | yes (mango mode) |

niri: placement uses `MoveWindowToMonitor`, `MoveWindowToWorkspace`,
`MoveWindowToFloating`/`MoveWindowToTiling`/`SetWindowFullscreen`, and
`MoveColumnToIndex` after focusing the window. Missing named workspaces are
created by focusing once.

MangoWM: placement uses `tagcrossmon,<tag>,<monitor>`, `togglefloating`,
`togglefullscreen`, and for floating windows `movewin` + `resizewin`. Clients
without a regular tag (scratchpad/special) are skipped on capture.

To add a compositor: implement `tsm::backend::Backend` (snapshot,
resolve/validate/ensure workspace, place, spawn) and declare `Capabilities`.

## DMS plugin

Files live in `dms-plugin/`:

- `plugin.json`: id `tilingSessionManager`, type `widget`, capability
  `dankbar-widget`, permissions `settings_read`, `settings_write`, `process`.
- `qmldir` + `TsmClient.qml`: shared adapter singleton. Runs `tsm` commands
  through one serialized queue; a command completes only after process exit and
  both stdout/stderr streams finish. Handles timeouts, JSON parsing, binary
  probe, explicit errors, app selection, and operation status. Shared by all
  bar/dock instances.
- `SessionWidget.qml`: thin bar/dock pill plus popout window.
  - Top row: Sessions / Save / Refresh buttons plus restore-target icon toggle
    on the right (current workspace/tag selected by default; click for saved
    workspace/tag; tooltip explains).
  - Sessions tab: session rows with Restore, Rename (inline field), Delete
    (inline confirm).
    Shows loading, empty, and adapter error states; restore failures are listed
    with details. Numeric shift and map flags (`--to-workspace`, `--map-ws`,
    `--to-monitor`, `--map-monitor`) are CLI-only.
  - Save tab: session name, scope toggle (current workspace/tag vs all
    windows), window list with checkboxes keyed by window id, Select included /
    Clear, Save button. Saves exact selected windows with `--include-window-id`.
  - Refreshes whenever the popout opens (`interactionActive`), on tab switch,
    scope change, and after save/rename/delete.
- `SessionSettings.qml`: `tsm` binary path, default "all windows" scope.

The plugin executes `tsm --json` for `list`, `apps`, `restore`, and `save`
(exact window ids), and plain `rename`/`delete --yes`. Install with
`make install`; it also reloads the plugin through DMS IPC. `make refresh`
reloads the installed plugin without rebuilding.

## JSON output

- `tsm list --json`: array of session objects.
- `tsm show <name> --json`: one session object.
- `tsm apps --json`: array of `{id, pid, app_id, title, exe, launch, cwd,
  monitor, workspace, geometry, state, included, matched_rule}`.
- `tsm restore --json`: `{session, backend, dry_run, restored, reused, planned,
  skipped, failed, entries: [{app_id, title, saved_monitor, saved_workspace,
  target_monitor, target_workspace, status, window_id, command, error}]}`.
  Statuses: `planned`, `restored`, `reused`, `skipped`, `failed`.
- `tsm rules test --json`: `{included, skip_launch, matched_rule, mode,
  command, cwd, workspace, monitor}`.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

Plugin checks (need `python3` and Qt6 QML tools `qmllint`/`qmlformat`):

```sh
make plugin-check   # plugin.json, qmldir, stubs, Makefile install list
make plugin-lint    # qmllint against committed QML stubs + qmlformat parse
```

Run everything CI runs with:

```sh
make ci
```

GitHub Actions (`.github/workflows/ci.yml`) runs on pull requests and pushes to
`main`: Rust format/clippy/tests/release build plus plugin manifest and QML
lint. `scripts/check-plugin.py` validates the manifest, qmldir registrations,
imports against `tests/qml/stubs/`, and the Makefile install list.

Tests cover the rules engine, storage/config, capture and restore with the mock
backend (remapping, rule overrides, failures, reuse, dry-run), niri and MangoWM
JSON parsing with captured fixtures, and CLI integration with the mock backend.

Live checks on a real compositor:

```sh
tsm apps --json
tsm save live-test
tsm restore live-test --dry-run
```

## Architecture Decision Records

- [0001: Rust, single crate, CLI-first](docs/adr/0001-rust-single-crate-cli-first.md)
- [0002: Config directory, TOML files, one file per session](docs/adr/0002-config-dir-toml-layout.md)
- [0003: Compositor backend trait with declared capabilities](docs/adr/0003-compositor-backend-trait.md)
- [0004: Full layout snapshot, default scope, launch metadata from /proc](docs/adr/0004-capture-model-layout-snapshot.md)
- [0005: Restore by spawning and matching, with target remapping](docs/adr/0005-restore-matching-and-target-remapping.md)
- [0006: Filter rules — global and per-session, first match wins](docs/adr/0006-filter-rules.md)
- [0007: DMS plugin is a thin client over `tsm --json`](docs/adr/0007-dms-plugin-thin-cli-json.md)
- [0008: DMS plugin as a bar widget with a popout window](docs/adr/0008-dms-bar-widget-popout.md)
- [0009: niri mapping — workspaces, columns, direct socket IPC](docs/adr/0009-niri-mapping.md)
- [0010: MangoWM mapping — per-monitor tags, mmsg JSON and dispatch](docs/adr/0010-mango-mapping.md)
- [0011: Testing via mock backend, captured fixtures, and atomic writes](docs/adr/0011-testing-and-persistence.md)
- [0012: DMS adapter uses a completion barrier, serialized queue, and shared singleton](docs/adr/0012-dms-adapter-completion-barrier-and-queue.md)

## Limitations

- niri floating window position is not restored (only floating/tiled state and
  column order).
- MangoWM tiling order within a tag follows launch order; master/stack sequence
  is not replayed.
- Matching a spawned window relies on `app_id`/`appid`; apps that set it late
  or change it need longer `restore_timeout_ms` or a rule `command` that sets
  it.
- Cross-compositor restore is best-effort: numeric workspaces map across niri
  index and MangoWM tag; named workspaces do not exist on MangoWM; column
  ordering is niri-only.
- Apps that fork and re-exec with different argv may need a rule override.

## License

MIT — see [LICENSE](LICENSE).
