# ADR 0008: DMS plugin as a bar widget with a popout window

- Status: Accepted (adapter structure amended by ADR 0012)
- Date: 2026-12-21

## Context

The GUI was requested as popup windows plus a possible bar widget. DMS supports
widget plugins (`type: "widget"`, capability `dankbar-widget`) that render a
bar/dock pill and a popout panel. A separate desktop widget or launcher surface
is not required for the first version.

## Decision

- Ship one plugin, id `tilingSessionManager`, `type: "widget"`, component
  `SessionWidget.qml`, settings `SessionSettings.qml`.
- The pill shows a `layers` icon in both horizontal and vertical bars. Clicking
  it opens the popout window.
- The popout has two tabs:
  - **Sessions**: optional numeric target workspace/tag field, session list
    with Restore, Rename, and Delete actions. Rename and delete use inline
    confirmation rows rather than modal dialogs.
  - **Save**: session name field, scope toggle (current workspace/tag vs all
    windows), running-window list with checkboxes, and a Save button. Excluded
    windows are dimmed but can still be selected explicitly.
- Permissions: `settings_read`, `settings_write`, `process`.
- Settings: binary path and default scope.

## Consequences

- Users can add the widget to the bar or dock through DMS settings; the popout
  is the popup window.
- Buttons are cached by DMS; renaming/deleting are inline flows so no extra
  modal API is needed.
- A standalone desktop widget or launcher provider can be added later as
  another component without changing the Rust side.
