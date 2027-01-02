# 157. Split the calls on native windows into four traits by purpose

Date: 2026-12-11

## Status

Accepted

## Context

GPUI, the UI framework, opens and draws Torchsnap's windows. Some things
about a window only the operating system can do, such as showing the
launcher without making Torchsnap the active app on macOS. The app calls
the system for these through traits in the crate `torchsnap-platform`, so
that each system can have its own implementation.

The calls serve different purposes. Some concern the launcher window and
others the windows with a title bar, such as Settings. Some do not concern a
window at all, such as asking where the mouse pointer is. A system does not
need or have all of them.

`torchsnap-platform` must not use GPUI (ADR 77). Yet under Wayland, one of
the two window systems on Linux, a window can be sized only through GPUI. So
the platform can't always do the whole job itself.

## Decision

The calls are split into four traits, one for each purpose:

- `Screens` tells which screens there are and where the pointer is.
- `OverlayWindow` says how the launcher window is to be opened, and places
  and shows it.
- `AuxiliaryWindow` has the calls on the windows with a title bar.
- `AppActivation` covers whether Torchsnap is the active app and whether it
  shows up in the Dock.

The traits get a window as its raw handle, the system's own reference to it,
and so need no type of GPUI.

Where GPUI has to do a part of the work, the platform only says what is to
be done, in plain values. `OverlayWindow` names the kind of window to open,
a pop-up or a dialog. When it is asked to place the window, it answers that
this is done, or which size the app has to give the window. One file of the
app, `shell/overlay.rs`, translates these answers into calls of GPUI. How
the launcher behaves on a system is decided in `torchsnap-platform`.

## Consequences

- A system implements the traits it needs, and the others refuse or do
  nothing. Linux has implementations of `OverlayWindow` (ADR 158) and
  `AuxiliaryWindow` only.
- Whoever adds a call on a native window puts it into the trait of its
  purpose. What GPUI has to do for it goes back to the app as a value.
