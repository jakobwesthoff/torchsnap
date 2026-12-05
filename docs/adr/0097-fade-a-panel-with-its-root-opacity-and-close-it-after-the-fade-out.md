# 97. Fade a panel with its root opacity and close it after the fade-out

Date: 2026-11-16

## Status

Accepted

Amends [74. Open windows through a registry that presents them by kind](0074-open-windows-through-a-registry-that-presents-them-by-kind.md)

Amended by [100. Show a panel from a task, outside the app borrow](0100-show-a-panel-from-a-task-outside-the-app-borrow.md)

## Context

The launcher left the screen at once when it hid, which Jakob found
abrupt, and AppKit's own close animation took about 170 ms, which he
found slow. He chose a short fade of our own: about 80 ms when the
launcher opens and about 100 ms when it closes, ease-out, and none under
macOS Reduce motion. The fade has to be cross-platform, so it cannot call
AppKit. It must not delay the first frame or keyboard focus, a show during
a fade-out must not flash or create a second window, and ADR 74 has the
launcher window exist only while shown.

## Decision

A panel with a transparent background fades by the opacity of its root
element. `torchsnap-ui::motion` holds `Tween`, an eased value that
retargets from where it is, and `window_fade`, which draws a window's root
at the window's current fade and asks for the next frame while it runs.
`fade_in` and `fade_out` set the fade. The curve is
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
`fade::close_faded` fades it out and calls `registry::close_after`, which
moves the window from `open` to a closing state and removes it through
`remove_window` when the timer ends. While it is closing the registry
reports it as not open. Opening it again cancels the close, presents the
panel again and calls `WindowSpec::revive`, so the same window comes back.
The callback given to `close_faded` runs once however the window ends.
The launcher uses it to release its mascot.

During the fade-out the window gives up its keyboard focus and a
full-size layer takes mouse input, so no action runs twice.

Reduce motion, and a window without `FADE`, close at once as before.

## Consequences

ADR 74's "closed on hide" now means closed after the fade-out: between a
hide and the end of the fade the launcher window still exists, although
the registry, the control channel and `is_visible` report it hidden. The
launcher opens with a panel frame rate that does not drop while the app is
inactive, because GPUI draws an inactive window at about 30 frames per
second.

GPUI applies opacity to every shape separately and does not composite the
window as a group, so overlapping shapes show through each other while the
fade runs. Only a transparent, borderless window fits: a titled window
would fade its content against an opaque background while the title bar
stayed drawn, and a real window fade needs the platform's window alpha.

Removing the fade means deleting `motion` and `shell/fade.rs`, the closing
state of the registry, `WindowSpec::FADE` and `revive`, and the few calls
in the launcher.
