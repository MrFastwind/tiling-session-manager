# ADR 0001: Rust, single crate, CLI-first

- Status: Accepted
- Date: 2026-12-21

## Context

The tool must be compiled, talk to two compositor IPCs, read and write
human-editable files, expose a terminal UI, and serve a DankMaterialShell
(QML) front end. The same logic must not be duplicated between the CLI and the
GUI.

## Decision

- Implement the core as one Rust package (`tiling-session-manager`) with a
  library crate `tsm` and one binary `tsm`.
- Put all session, rule, capture, restore, and compositor logic in the library.
- Make the CLI the primary interface. The TUI and the DMS plugin call the same
  library or the same binary with `--json`.
- Dependencies stay small: `clap`, `serde`/`serde_json`, `toml`, `regex`,
  `anyhow`, `libc`, `ratatui`.

## Consequences

- One static-ish binary to install; the DMS plugin needs no compiled QML
  extension.
- GUI and terminal behaviour cannot drift because they share code paths.
- The plugin depends on `tsm` being in `PATH` (or configured by absolute path).
- Adding a new compositor means changing the library only; every front end
  gains support.
