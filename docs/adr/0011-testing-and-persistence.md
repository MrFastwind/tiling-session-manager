# ADR 0011: Testing via mock backend, captured fixtures, and atomic writes

- Status: Accepted
- Date: 2026-12-21

## Context

Most CI and development environments have neither niri nor MangoWM running.
Restore has side effects (spawning apps, moving windows) and must be tested
without touching a live desktop.

## Decision

- `MockBackend` keeps an in-memory snapshot, records spawn argv and placement
  calls, and simulates spawned windows appearing immediately. It has a
  niri-like mode (columns, named workspaces) and a mango-like mode (tags,
  floating geometry).
- Restore tests use the mock to assert:
  - spawn argv and cwd overrides, `{cwd}` expansion;
  - placements per entry, including workspace/monitor remapping and shifts;
  - rule precedence, allowlist mode, skip, exclude;
  - dry-run has no side effects;
  - failure reporting and fail-fast vs `--continue-on-error`;
  - reuse-existing mode.
- Compositor parsing is tested with captured JSON fixtures under
  `tests/fixtures/`: niri `Outputs`/`Workspaces`/`Windows` replies and mango
  `all-monitors`/`all-tags`/`all-clients` replies. Fixtures are plain captured
  payloads, never hand-written abstractions.
- CLI integration tests run the compiled binary with `--config-dir <temp>`
  against the mock backend and validate JSON output and exit codes.
- Persistence uses `flock` on `<config-dir>/.lock` for save/rename/delete and
  atomic temp-file + rename writes so a crash never leaves a half-written
  session.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and
  `cargo test` are the required gates.

## Consequences

- All behaviour except real compositor IPC dispatch is covered offline.
- Manual live checks are limited to: `tsm apps --json`, `tsm save` on a live
  session, and `tsm restore --dry-run` before a real restore on niri and
  MangoWM.
- When niri or mango changes IPC fields, update the fixture from a live capture
  and the matching parser.
