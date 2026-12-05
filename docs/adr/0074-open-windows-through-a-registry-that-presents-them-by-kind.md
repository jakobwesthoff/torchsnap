# 74. Open windows through a registry that presents them by kind

Date: 2026-11-15

## Status

Accepted

Supersedes [2. Use platform abstraction trait for launcher window behavior](0002-use-platform-abstraction-trait-for-launcher-window-behavior.md)

Supersedes [3. Use programmatic window creation](0003-use-programmatic-window-creation.md)

Amends [20. Size launcher webview to content and shrink on hide](0020-size-launcher-webview-to-content-and-shrink-on-hide.md)

Supersedes [34. Custom title bar for auxiliary windows with native controls hidden](0034-custom-title-bar-for-auxiliary-windows-with-native-controls-hidden.md)

Amended by [97. Fade a panel with its root opacity and close it after the fade-out](0097-fade-a-panel-with-its-root-opacity-and-close-it-after-the-fade-out.md)

Amended by [100. Show a panel from a task, outside the app borrow](0100-show-a-panel-from-a-task-outside-the-app-borrow.md)

## Context

The tray, the app actions, the host services and the control channel
open windows without knowing their types. GPUI closes a window itself
only for the native close button, so Cmd+W, the control channel and quit
need their own close path. The launcher must become key without
activating the app (ADR 72), while an auxiliary window of an Accessory
app becomes key only after the app activated.

## Decision

Each window type implements `WindowSpec` and registers itself with
`registry::register`. Callers open windows by `OpenRequest`, which names
the window and carries its parameters. At most one window of each
`WindowId` exists, and it exists only while shown.

A spec's `PRESENTATION` decides how the registry shows it:

- `Activate`: the window is centred on the visible area of the display
  under the cursor, gets the collection behaviour that lets it follow
  the user between Spaces, the close button follows `may_close`, and the
  app is activated.
- `Panel` (the launcher): the platform makes the window a borderless
  pop-up before its first frame. `WindowSpec::place` computes the frame
  on the work area of the screen under the cursor, which is set and
  shown without activating the app. A panel that cannot be placed and
  shown is removed and reported as `ShellError::OpenFailed`.

`registry::close` asks `may_close` and returns whether the window
closed. `registry::force_close` skips it, for quit and for a finished
welcome. Cmd+W, the should-close callback and the control command
`window.close` use `close`. Only the registry calls `remove_window`, and
it drops its entry when GPUI closes a window on its own.

The launcher window is closed on hide instead of being shrunk to 1x1 px
(ADR 20), and its size rules (ADR 20, 71, 72) stay in
`launcher/placement.rs`.

Every window keeps the native title bar and traffic lights, and none
draws its own window controls (ADR 34). The console and update windows
use the default title bar. The welcome and settings windows let their
content run under a transparent one, and the settings window moves the
lights with `traffic_light_position`.

## Consequences

A new window needs a `WindowSpec` and a `register` call, and no caller
changes. A window whose `may_close` answer changes calls
`registry::sync_close_button`. The launcher is dismissed through the
registry when it loses key status or a mouse-down lands outside its
card, so no hidden launcher window exists between shows.
