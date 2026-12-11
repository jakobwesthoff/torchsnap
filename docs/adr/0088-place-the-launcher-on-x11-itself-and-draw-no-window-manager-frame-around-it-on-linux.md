# 88. Place the launcher on X11 itself and draw no window manager frame around it on Linux

Date: 2026-12-11

## Status

Accepted

Amends [83. Choose each Linux service's implementation from what the desktop session offers, once at start](0083-choose-each-linux-service-s-implementation-from-what-the-desktop-session-offers-once-at-start.md)

## Context

ADR 83 chose `DialogOverlay` for every session with a display server and left the position of the window to the compositor. On X11 it was untried. In an XFCE session (xfwm4) the launcher opened at the top left of the screen. A Wayland client cannot place its window, but an X11 client can.

GPUI 0.3 has no call that moves a window. On X11 it applies the origin of `WindowOptions::window_bounds` when it creates the window. GPUI's display on X11 is the whole X screen, which spans every monitor.

The launcher's window options set no `window_decorations`. GPUI then requests server-side decorations (`_MOTIF_WM_HINTS` with decorations on), and xfwm4 and KWin drew a title bar and border around the launcher.

## Decision

**X11 gets its own overlay.** `X11Overlay` (`linux/x11_overlay.rs`) is chosen for a session whose display server is X11. `DialogOverlay` is chosen for Wayland only and is unchanged. Both open the window as `OverlayCreation::Dialog`.

**The frame is the one of ADR 11.** The app computes it as before, centred horizontally on the work area with the card a quarter of the work area's height below its top, and calls `place`. `X11Overlay::place` moves the window to the frame's origin with `ConfigureWindow` on its own x11rb connection, using the window id of the raw handle, and returns `Placed::ResizeTo` so GPUI sizes the window. It returns only once the window's top left corner is at the target on the screen, or after 100 ms, and only then does GPUI resize the window.

**The work area.** `X11Overlay::work_area` is the monitor under the pointer (RandR monitors, primary first when the pointer is on none), cut to the `_NET_WORKAREA` rectangle of the current desktop where the two overlap. Without that property, or when it does not overlap the monitor, it is the whole monitor.

**Coordinates.** The overlay hands the app logical pixels with the y axis mirrored at 0, so that `y` grows upwards as it does for the frames of macOS, and converts back in `place`. The scale is the width of the X screen in pixels divided by the width of GPUI's display, measured by each `work_area` call.

**No frame on Linux.** The launcher's options set `window_decorations` to `Client` on Linux and leave it unset on macOS. The other windows already set `Client` in `shell/chrome.rs`.

## Consequences

- Without a compositor the launcher has no title bar and no border either: `_MOTIF_WM_HINTS` is `0x2, 0, 0, 0, 0` and `_NET_FRAME_EXTENTS` is 0, 0, 0, 0, as with a compositor. It is placed like the one with a compositor. Its transparent area is opaque black, although the window has a 32-bit visual.
- On XFCE without a compositor, a launcher whose move `place` did not wait for stayed at the position GPUI created it at (2, 27) in 5 of 8 runs. With the wait it was centred in 8 of 8 runs.
- Tried in the VMs on 2026-12-11: on XFCE (X11, compositor on) the launcher is centred horizontally with the card at 290 px, which is 27 px for the panel plus a quarter of the 1053 px work area, with no title bar and `_MOTIF_WM_HINTS` set to no decorations. On KDE (Wayland) it has no title bar and KWin keeps the position. On GNOME (Wayland) it is centred without a frame, as before. In XFCE and KDE the launcher has a taskbar entry. Several monitors and a scale other than 1 on X11 were not tried.
