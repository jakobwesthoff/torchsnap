# 100. Show a panel from a task, outside the app borrow

Date: 2026-11-17

## Status

Accepted

Amends [74. Open windows through a registry that presents them by kind](0074-open-windows-through-a-registry-that-presents-them-by-kind.md)

Amends [97. Fade a panel with its root opacity and close it after the fade-out](0097-fade-a-panel-with-its-root-opacity-and-close-it-after-the-fade-out.md)

## Context

The registry placed and ordered the launcher front inside the update of
its window, with the `App` borrowed. AppKit runs GPUI's window callbacks
for a move, a resize and a frame request synchronously from `setFrame:`
and `makeKeyAndOrderFront`. Those callbacks update the window through an
`AsyncApp`, which cannot borrow the `App` while the update is under way,
so each of them failed with `RefCell already borrowed`, logged an error
on every show of the launcher, and lost its work (the bounds change, the
frame request).

## Decision

`registry::show_panel` decides the frame inside the update and runs the
two native calls in a foreground task, where no update is under way. The
task acts only when its window is still the open one of its id, so a
window that was hidden, is fading out or was replaced since is left
alone. It takes the raw window handle afresh before each native call.

What belongs to the shown panel follows in the task once both calls
succeeded: the fade-in starts and the show is counted for
`shownCount`. A window that fades out and comes back counts again. A
show task acts only while it is the latest show scheduled for its
window, so a window opened, closed and opened again within one turn is
ordered front and counted once. A panel whose native call is refused is
removed in the task and the refusal is logged.

## Consequences

`registry::open` answers once the show is scheduled. A panel without a
frame is still reported as `ShellError::NotShown`; a panel whose native
call is refused is not reported to the caller, only logged and left out
of `shownCount`. The control command `window.open` for the launcher
therefore answers once the open is scheduled. The control commands
`show` and `toggle` never reported a failed open and still do not.

The fade-in starts after the panel is ordered front, as ADR 97 says, and
the native calls, the fade and the count land on the executor turn after
the open. Tests that read them run the executor first.

AppKit's callbacks now succeed during the placing, so the frame request
draws a frame inside `setFrame:` before the panel is ordered front.
