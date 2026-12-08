# 64. Show the launcher's scrollbars on hover only and follow macOS in the other windows

Date: 2026-12-03

## Status

Accepted

## Context

Every scrollbar of the GPUI windows followed the system's answer to whether
idle scrollbars hide (GPUI's `should_auto_hide_scrollbars`, which reads
`NSScroller.preferredScrollerStyle`). On a system that hides them, a bar shows
while the pointer is in the 12 pt strip along the edge or drags the thumb, and
fades after it leaves. On a system that shows them, the bar stays and takes a
strip of its own beside the content, as macOS does for its own views.

With "Show scroll bars: Automatically based on mouse or trackpad" and a mouse
without gestures attached, macOS answers "show" for every app, about two
seconds after the app finished launching. On such a Mac the launcher's result
list, and the lists, grids and scrolling areas of gadget views in the
launcher, showed a bar at all times and gave up 12 pt of width to its strip.
In the emoji grid that can cost a column. Measured with a test instance on the
maintainer's Mac on 2026-12-03.

An earlier decision wanted bars in the launcher's lists only if they take no
room and show on hover, and otherwise none. Another one gave an always shown
bar its own strip, as on macOS. On a Mac with a mouse the second overrode the
first in the launcher.

The launcher is a panel that opens for a moment and is driven by the keyboard.
Settings, the developer console and the update window are ordinary windows in
which people read and use the mouse.

## Decision

A scrollbar has a visibility in `torchsnap-ui`, `ScrollbarVisibility`:
`FollowSystem` (the default: what macOS answers), `OnHover` (the hiding
behaviour whatever macOS answers, never a strip), `Always` (shown with its
strip) and `Never` (no bar, no strip; the wheel, the trackpad and the keyboard
still scroll). Only a bar that is shown all the time takes a strip.

The launcher shows its bars on hover only: its result list sets `OnHover` on
its own bar, and the owners of the gadget views and inline views in the
launcher answer `OnHover` from `TreeOwner::scrollbars`, which the renderer
passes to every list, grid and scrolling `div` of the tree. Settings, the
console and the update window follow macOS; the gadget pages in Settings
answer `FollowSystem`. A gadget `div` with `overflow: scroll` keeps its bar
shown in every window, as its author asked. No window uses `Never` yet.

A gadget cannot choose a bar's visibility beyond `overflow`. Whether it should
is open in todo
`01M8XSVA1EHQ2PDZ4HD0T6N9CE-let-a-gadget-choose-how-the-scrollbar-of-its-scroll-views-shows.md`.

The track keeps 2 pt free at each end (`TRACK_INSET`), so at the start and the
end of the range the thumb's rounded end does not touch the scroll view's
edge, as on macOS. The thumb's length stays proportional to the visible share
of the content, at least 24 pt. A scroll view whose content runs under the
transparent title bar of its window insets its track further: the Settings
page keeps the track the title bar's height (32 pt) below the top and the
window's corner radius (17 pt) above the bottom, while the content scrolls
under both.

## Consequences

The launcher keeps its full width with a mouse attached, and its bars look
the same on every Mac. The other windows behave like the system's own.

The same gadget tree shows its bar differently in the launcher and in a
Settings page on a Mac set to show scrollbars.

GPUI's test platform answers that bars do not hide, so the reference pictures
of the other windows show their bars, and those of the launcher do not.
