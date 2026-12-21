# ADR 0002: Config directory, TOML files, one file per session

- Status: Accepted
- Date: 2026-12-21

## Context

Users need to edit filter rules by hand, keep sessions in dotfiles or sync
them, and inspect or patch a saved session without dumping a single huge file.
The DMS plugin must be able to list and modify sessions quickly.

## Decision

- Config directory resolution order:
  1. `--config-dir`
  2. `TSM_CONFIG_DIR`
  3. `$XDG_CONFIG_HOME/tiling-session-manager`
  4. `~/.config/tiling-session-manager`
- Directory layout:
  - `config.toml`: global settings, global `[[rules]]`, `rules_mode`,
    `restore_timeout_ms`.
  - `sessions/<name>.toml`: one session per file.
  - `.lock`: advisory `flock` file for mutating commands.
- Use TOML for both config and sessions. Every file carries
  `schema_version = 1`; loaders reject unknown versions.
- Writes are atomic: write a temporary file in the same directory, `fsync`,
  then rename over the target.
- Session names are restricted to ASCII letters, digits, `-`, `_` and spaces.
  Dots are forbidden so names can never escape `sessions/`.

## Consequences

- Sessions can be versioned or shared individually; `git diff` stays readable.
- A corrupt session file fails `tsm list` loudly with the file path instead of
  being skipped silently.
- Renaming a session rewrites the file with the new `name` and removes the old
  file. No cross-file index exists to get out of sync.
- Schema migrations can branch on `schema_version` later.
