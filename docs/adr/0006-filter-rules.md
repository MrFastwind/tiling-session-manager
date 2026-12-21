# ADR 0006: Filter rules — global and per-session, first match wins

- Status: Accepted
- Date: 2026-12-21

## Context

Some windows should never be saved (password managers, chat), some saved
windows need a different launch command, and some sessions need their own
exceptions. Rules live inside the config directory so they can be edited and
versioned with sessions.

## Decision

- Rules live in two places: `config.toml` (`[[rules]]`, `rules_mode`) and
  `sessions/<name>.toml` (`[[rules]]`, optional `rules_mode`).
- Evaluation order on restore: session rules first, then global rules. First
  matching rule wins. If no rule matches, the mode decides: `exclude` mode
  includes the window, `allowlist` mode excludes it.
- Match fields (`match_app_id`, `match_title`, `match_exe`, `match_workspace`,
  `match_monitor`) are ANDed. Each is a case-insensitive glob (`*`, `?`) that
  matches the whole value, or `re:<regex>` for a raw regular expression.
  `match_workspace` matches the workspace value without the `tag:`/`index:`
  prefix.
- Actions:
  - `exclude`: drop from capture and skip on restore.
  - `include`: include even in allowlist mode.
  - `restart` (default): include and relaunch; optional overrides `command`,
    `cwd`, `workspace`, `monitor` apply on restore.
  - `skip`: keep in the session file but do not launch on restore.
- `command` is an argv array; `{cwd}` in any argument expands to the entry cwd
  or the rule's `cwd`.
- `tsm rules test` explains the decision and which rule matched, optionally with
  `--session <name>` to include session rules.

## Consequences

- Rule semantics are deterministic and easy to explain in one command.
- Capture only needs inclusion/exclusion; overrides are evaluated at restore so
  fixed rules affect sessions saved before the fix.
- A rule with no match fields matches every window, which is valid for
  catch-all allowlist/deny-all setups but must be used deliberately.
