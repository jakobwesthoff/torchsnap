# 158. Open the launcher on Linux as a dialog and place it only on X11

Date: 2026-12-11

## Status

Accepted

## Context

The launcher is a transparent window without a frame that comes up over the
other windows and takes the keyboard at once. In it stands the card with the
search field and the results. The card should be a quarter down the work
area, the part of the screen that panels and docks leave free, on the screen
under the cursor (ADR 22).

Linux has two window systems, and they differ in what they allow:

- Under Wayland, the compositor places the windows. That is the program of
  the desktop that draws them all on the screen. A window can't choose its
  position, and the core protocol does not tell it the work area. An
  extension, layer-shell, is made for windows like the launcher, but GNOME
  does not offer it.
- Under X11, a program may move its own windows and can ask for the monitors
  and the work area. GPUI, the UI framework, can't do that for us, though.
  It has no call that moves a window, and it reports all monitors together
  as one display.

## Decision

On both systems the launcher opens as a dialog that belongs to no other
window, already visible and with the keyboard focus. Each system has an
implementation of the trait `OverlayWindow` (ADR 157).

**On Wayland the compositor places the launcher** (`DialogOverlay`).
Torchsnap only sets the size. To find out how tall the card may be, it takes
the height of the display and subtracts 32 pixels, the height of GNOME's top
bar.

GPUI knows which display the window is on only after the window is shown.
Until then Torchsnap calculates with the tallest display. If the launcher
turns out to be on a lower one, Torchsnap fits it again.

**On X11 Torchsnap places the launcher itself** (`X11Overlay`), by the rule
of ADR 22. It asks the X server for the monitor under the pointer and for
the work area, and moves the window there over a connection of its own. Then
GPUI sets the size.

The move has to be finished before that, or the launcher can stay at its old
position. This happened in 5 of 8 runs on XFCE without a compositor, which
is optional under X11 and there only blends transparent windows. So
Torchsnap waits until the window has arrived, but for 100 ms at most.

**The launcher asks for no frame.** If GPUI is told nothing, it asks the
desktop to draw one, and XFCE and KDE Plasma then put a title bar and a
border around the launcher. So on Linux the launcher says that it draws its
frame itself, and draws none.

## Consequences

- Under Wayland the desktop decides where the launcher appears. GNOME, for
  example, centres it from version 47 on.
- The 32 pixels are subtracted on every Wayland desktop, also where the
  panel has another height or is at the bottom.
- The wait on X11 occupies the main thread, so Torchsnap draws nothing
  during it.
- On an X11 desktop without a compositor the area around the card is black
  and not transparent.
- KDE Plasma and XFCE show the launcher in the taskbar while it is open.
