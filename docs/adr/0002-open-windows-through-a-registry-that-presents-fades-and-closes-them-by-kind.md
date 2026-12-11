# 2. Open windows through a registry that presents, fades and closes them by kind

Date: 2026-03-24

## Status

Accepted

Amends [11. Size the launcher window to its card and place the card in the work area of the screen under the cursor](0011-size-the-launcher-window-to-its-card-and-place-the-card-in-the-work-area-of-the-screen-under-the-cursor.md)

Amended by [75. Take GPUI from its crates.io releases and open windows on a later turn](0075-take-gpui-from-its-crates-io-releases-and-open-windows-on-a-later-turn.md)

Amended by [81. Draw one title bar for the auxiliary windows](0081-draw-one-title-bar-for-the-auxiliary-windows.md)

## Context

The tray, the app actions, the host services and the control channel
open windows without knowing their types. GPUI closes a window itself
only for the native close button, so Cmd+W, the control channel and quit
need their own close path. The launcher must become key without
activating the app, while an auxiliary window of an Accessory
app becomes key only after the app activated.

The launcher fades in and out. The fade has to be cross-platform, so it
cannot call AppKit. It must not delay the first frame or keyboard focus,
and a show during a fade-out must not leave two launcher windows.

AppKit runs GPUI's window callbacks for a move, a resize and a frame
request synchronously from `setFrame:` and `makeKeyAndOrderFront`. Those
callbacks update the window through an `AsyncApp`, which cannot borrow the
`App` while an update is under way. Placing and ordering the panel front
inside the update of its window made each of them fail with `RefCell
already borrowed` and lose its work.

## Decision

Each window type implements `WindowSpec` and registers itself with
`registry::register`. Callers open windows by `OpenRequest`, which names
the window and carries its parameters. At most one window of each
`WindowId` exists, and it exists only while shown.

Operating-system window behaviour that GPUI has no API for sits behind the
`NativeWindow` trait of `torchsnap-platform`, which names a window by its
raw handle. It has the calls `prepare_panel`, `set_frame`,
`show_without_activation`, `set_collection_behavior`, `set_close_enabled`,
`unhide_app`, `deactivate_app` and `set_regular_activation`, and the
queries for the screens and the cursor. `macos/window.rs` implements it with
AppKit, `unsupported/window.rs` answers the calls that change a window with an
error, and a recording fake in `fake/` serves tests.

A spec's `PRESENTATION` decides how the registry shows it:

- `Activate`: the window is centred on the visible area of the display
  under the cursor, gets the collection behaviour that lets it follow
  the user between Spaces, the close button follows `may_close`, and the
  app is activated.
- `Panel` (the launcher): the platform makes the window a borderless
  pop-up before its first frame. `WindowSpec::place` computes the frame
  on the work area of the screen under the cursor. The panel is set and
  shown without activating the app.

`registry::show_panel` decides the frame inside the update and runs the
two native calls (set the frame, order front) in a foreground task, where
no update is under way. Ordering front first unhides a hidden app
(`NativeWindow::unhide_app`), which does not activate it, because a hidden
app shows none of its windows. The task acts only when its window is still
the open one of its id, so a window that was hidden, is fading out or was
replaced since is left alone. It takes the raw window handle afresh before
each native call.

A panel that has no frame is removed and `registry::open` reports
`ShellError::NotShown`. `registry::open` answers once the show is
scheduled. A panel whose native call is refused is removed in the task,
the refusal is logged, and the caller is not told. The control command
`window.open` for the launcher therefore answers once the open is
scheduled, and the control commands `show` and `toggle` never reported a
failed open.

What belongs to the shown panel follows in the task once both calls
succeeded: the fade-in starts and the show is counted for `shown_count`. A
window opened, closed and opened again within one turn is ordered front
and counted once, as the first window is no longer the open one when its
task runs.

A panel with a transparent background fades by the opacity of its root
element. `torchsnap-ui::motion` holds `Tween`, an eased value that
retargets from where it is, and `window_fade`, which draws a window's root
at the window's current fade and asks for the next frame while it runs.
`fade_in` and `fade_out` set the fade. The fade is about 80 ms when the
launcher opens and about 100 ms when it closes. The curve is
`1 - (1 - t)^EASE_EXPONENT`, and `motion::duration` is the only place
Reduce motion is read: it turns every duration to zero. The fade uses the
executor's clock, so tests move it together with the close timer.

A window declares `WindowSpec::FADE` with its two durations. The registry
makes it transparent while it is built, so the first frame is already
transparent, and starts the fade-in once the panel is shown. The fade's
clock starts one frame later, at the first frame the display delivers:
creating and ordering the window front takes about 30 ms and the display
delivers no frame before the window is on screen, so a clock that started
earlier spent the fade out of sight.

`fade::close_faded` fades the panel out and calls `registry::close_after`,
which moves the window from `open` to a closing state and removes it
through `remove_window` when the timer ends. While it is closing the
registry reports it as not open. Opening it again removes the fading
window at once and builds a new one, which is presented and counted as any
new window. Before it removes a window in either case, and when the timer
ends, the registry calls `WindowSpec::before_remove`. The launcher ends its
view's session there, so the fading window draws its view until it goes and
the host has closed the session before the new window opens its own. During the fade-out the window gives up its keyboard
focus and a full-size layer takes mouse input, so no action runs twice.
Reduce motion, and a window without `FADE`, close at once.

`registry::close` asks `may_close` and returns whether the window
closed. `registry::force_close` skips it, for quit and for a finished
welcome. Cmd+W, the should-close callback and the control command
`window.close` use `close`. Only the registry calls `remove_window`, and
it drops its entry when GPUI closes a window on its own.

The launcher window is closed on hide instead of being shrunk to 1x1 px
(ADR 11), after the fade-out. Its size rules (ADR 11) stay in
`launcher/placement.rs`.

Every window keeps the native title bar and traffic lights, and none
draws its own window controls. The console and update windows
use the default title bar. The welcome and settings windows let their
content run under a transparent one, and the settings window moves the
lights with `traffic_light_position`.

## Consequences

A new window needs a `WindowSpec` and a `register` call, and no caller
changes. A window whose `may_close` answer changes calls
`registry::sync_close_button`. The launcher is dismissed through the
registry when it loses key status or a mouse-down lands outside its
card, so no hidden launcher window exists between shows.

Between a hide and the end of the fade the launcher window still exists,
although the registry, the control channel and `is_visible` report it
hidden. The launcher opens with a panel frame rate that does not drop
while the app is inactive, because GPUI draws an inactive window at about
30 frames per second.

The native calls, the fade and the count land on the executor turn after
the open, so tests that read them run the executor first. AppKit's
callbacks succeed during the placing, so the frame request draws a frame
inside `setFrame:` before the panel is ordered front.

GPUI applies opacity to every shape separately and does not composite the
window as a group, so overlapping shapes show through each other while the
fade runs. Only a transparent, borderless window fits: a titled window
would fade its content against an opaque background while the title bar
stayed drawn, and a real window fade needs the platform's window alpha.

Removing the fade means deleting `motion` and `shell/fade.rs`, the closing
state of the registry, `WindowSpec::FADE`, and the few calls in the
launcher.
