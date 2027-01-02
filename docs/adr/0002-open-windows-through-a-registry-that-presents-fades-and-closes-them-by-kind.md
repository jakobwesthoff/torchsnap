# 2. Open windows through a registry that presents, fades and closes them by kind

Date: 2026-03-24

## Status

Accepted

Amends [11. Size the launcher window to its card and place the card in the work area of the screen under the cursor](0011-size-the-launcher-window-to-its-card-and-place-the-card-in-the-work-area-of-the-screen-under-the-cursor.md)

Amended by [67. Draw one title bar for the auxiliary windows](0067-draw-one-title-bar-for-the-auxiliary-windows.md): the four auxiliary windows draw one title bar of Torchsnap's own, and every way of closing a window asks `may_close`.

Amended by [68. Choose each Linux service's implementation from what the desktop session offers, once at start](0068-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md): the calls on windows are split into four traits by purpose, and Linux has launcher windows of its own for Wayland and X11.

Amended by [82. Let a window show something before it fades out](0082-let-a-window-show-something-before-it-fades-out.md): a window can show something before its fade-out starts, through `WindowSpec::before_fade_out`.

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

`App::open_window` of GPUI returns a `Task<Result<WindowHandle<V>>>` and
takes a `'static` build closure. The task runs on a later turn of the
foreground executor. Dropping it before it runs creates no window; once it
has run, no drop removes the window. GPUI has no helper for a window of
which at most one may exist: a caller that opens it again while it is
being created gets a second window.

## Decision

Each window type implements `WindowSpec` and registers itself with
`registry::register`. Callers open windows by `OpenRequest`, which names
the window and carries its parameters. At most one window of each
`WindowId` exists, and it exists only while shown.

Operating-system window behaviour that GPUI has no API for sits behind
traits of `torchsnap-platform` that name a window by its raw handle, split
by purpose (ADR 68): `Screens` (the screens and the cursor),
`OverlayWindow` (the launcher window: `prepare`, `place`, `show`),
`AuxiliaryWindow` (`set_collection_behavior` and `set_close_enabled` on the
titled windows) and `AppActivation` (`deactivate_app` and
`set_regular_activation`). A recording fake serves tests.

The registry keeps three states per window id: the opening window, at most
one per id, the open one and the closing one.

- `registry::open` of a window that does not exist asks GPUI for it and
  returns once the request is taken. Errors known at once
  (`NotRegistered`, `Unavailable`, `WrongRequest`) are returned. A
  failure later on is logged.
- The build closure puts the window into the registry in the update that
  creates it, so no window exists that the registry does not know.
- The presentation (activating, the panel show, the counts) runs in a
  continuation after the creation, as long as the window is still the
  open one of its id.
- An open of an id that is opening creates no second window. The latest
  such request wins and is applied to the window through `open` once it
  exists.
- A close of an id that is opening drops GPUI's creation task before it
  runs, so no window appears. A close between the creation and the
  continuation closes the window and drops the pending request.
- `registry::open_then` calls back with the outcome once the window is
  shown or the open failed. The control command `window.open` answers
  through it, for every window: once the window is shown, `-1` when it
  was closed before it existed, `-3` when GPUI could not create it or
  the launcher's show was refused.

A spec's `PRESENTATION` decides how the registry shows it:

- `Activate`: the window is centred on the visible area of the display
  under the cursor, gets the collection behaviour that lets it follow
  the user between Spaces, the close button follows `may_close`, and the
  app is activated.
- `Panel` (the launcher): `OverlayWindow::prepare` runs before its first
  frame. `WindowSpec::place` computes the frame on the work area the
  overlay names. The panel is placed and shown without activating the app.

`registry::show_panel` runs the two platform calls (`OverlayWindow::place`
and `OverlayWindow::show`) outside any update. On macOS `show` first
unhides a hidden app without activating it, because a hidden app shows
none of its windows. The calls act only while their window is still the
open one of its id, so a window that was hidden, is fading out or was
replaced since is left alone. The raw window handle is taken afresh before
each platform call.

A panel that has no frame, or whose platform call is refused, is removed,
and the open ends with `ShellError::NotShown`; the refusal is logged.

What belongs to the shown panel follows once both calls succeeded: the
fade-in starts and the show is counted for `shown_count`.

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

The registry registers GPUI's should-close callback for every window it
opens: the callback refuses the close and calls `registry::close` on the
next turn, so `may_close` holds for every way of closing a window. The
title bar of the auxiliary windows is ADR 67.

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

`registry::open` returns before the window exists. Code that needs the
window waits through `open_then`, such as the shortcut view the launcher
opens. Tests open windows through `shell::testing::open`, which runs the
executor until it parks. The control thread waits for `window.open`
through `MainThread::ask_deferred`; after its 2 s timeout it answers `-4`,
and the window may still open. While the launcher is being created it is
not visible to the session: a hide or dismiss in that turn does nothing and
the launcher appears, and a second hotkey press shows it instead of
toggling it off. When the welcome window's creation fails after
`windows::welcome::lifecycle::maybe_open` got `Ok`, the welcome stays pending, and the first
automatic update check waits until the next start.

The platform calls, the fade and the count land on later executor turns
than the open, so tests that read them run the executor first. AppKit's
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
