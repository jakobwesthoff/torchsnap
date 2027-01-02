# 155. Draw one title bar for the auxiliary windows

Date: 2026-12-10

## Status

Accepted

## Context

The launcher is a window without a frame. The other windows of Torchsnap,
such as the settings or the welcome window, are ordinary ones: the user
moves, resizes and closes them. These auxiliary windows need a title bar
for that.

On Linux, not every desktop draws one. With Wayland, a window can ask the
desktop for a frame through the protocol `xdg-decoration`. KDE Plasma offers
it, and GNOME does not. So on GNOME every program draws its own frame, and a
window of Torchsnap without one could not be moved, resized or closed with
the mouse.

GPUI, the UI framework, tells for each window whether the system or the app
draws the frame, and it has the calls that a drawn frame needs.

## Decision

All auxiliary windows have the same title bar, in Torchsnap's own look, on
every system. The component `WindowChrome` in `crates/torchsnap-ui` draws
it, and no window builds a frame of its own. The bar shows the title in the
middle. In the settings window it has no title and floats over the content,
so the settings pages keep that strip free.

**On macOS the system keeps its part.** The bar is only the background and
the title. The system's own window buttons sit in it, and the system moves
the window when the user drags the bar.

**On Linux the app draws all of the frame.** It asks every desktop to leave
the frame to it, also KDE Plasma, which could draw one. `WindowChrome` then
adds what the system provides on macOS:

- The bar has buttons to close, minimize and maximize. The desktop decides
  on which side they are, and which of the last two it offers.
- Dragging the bar moves the window, a double click maximizes it, and a
  right click opens the window menu of the desktop.
- The window gets a border to resize it and a shadow. An edge that the
  desktop has tiled, as all four are on a maximized window, gets neither.

**The drawn close button goes through the registry of windows** (ADR 2), as
the system's own close does. So a window that must not close yet stays. The
welcome window shows no close button until the user has finished it.

**The drawn window buttons can't be reached with Tab.** This is an exception
to the rule that every control can (ADR 90). They keep their role and their
label for screen readers.

## Consequences

- A Linux desktop can still draw its own frame against the request. The
  window then has two bars, the one of the desktop and Torchsnap's with the
  title below it.
- GPUI's test platform can't move, resize, minimize or maximize a window. A
  change of these parts has to be tried on a real Linux desktop.
