# 68. Choose each Linux service's implementation from what the desktop session offers, once at start

Date: 2026-12-11

## Status

Accepted

Amends [2. Open windows through a registry that presents, fades and closes them by kind](0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md)

Amends [4. Keep the app Accessory by default and offer Show in Dock](0004-keep-the-app-accessory-by-default-and-offer-show-in-dock.md)

Amends [65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only](0065-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-ship-the-emoji-font-there-and-branch-for-macos-and-linux-only.md)

Amended by [101. Offer each system command on Linux where the session has a way for it](0101-offer-each-system-command-on-linux-where-the-session-has-a-way-for-it.md): the `Features` flags of the system commands differ from one session to the next.

Amended by [109. Put a desktop's own way first where the general way does the wrong thing](0109-put-a-desktop-s-own-way-first-where-the-general-way-does-the-wrong-thing.md): a desktop's own way goes before the general one where the general one does the wrong thing.

## Context

Under ADR 65, `linux/mod.rs` builds the Linux `Platform` from the
services Linux has and takes the rest from `Platform::unsupported()`.
Every main-thread service, the window calls among them, was the
unsupported one on Linux, so the launcher had no Linux window.

Linux desktops offer different mechanisms for the same service. GNOME's
compositor has no layer-shell, which KDE Plasma and other compositors
offer. A Wayland window cannot place itself, the core protocol tells it
no work area, and GPUI learns the display a window is on only after the
window is shown. The macOS launcher is an `NSPanel` that the app places
through AppKit, behind one trait, `NativeWindow`, that also held the
screens, the app's activation and the calls on the titled windows.

ADR 33 keeps GPUI out of `torchsnap-platform`. A window is opened through
GPUI in the app, and a Wayland window is sized only through GPUI.

GPUI 0.3 has no call that moves a window. On X11 it applies the origin of
`WindowOptions::window_bounds` when it creates the window. GPUI's display
on X11 is the whole X screen, which spans every monitor. A Wayland client
cannot place its window, but an X11 client can. Without
`window_decorations` GPUI requests server-side decorations
(`_MOTIF_WM_HINTS` with decorations on), and xfwm4 and KWin drew a title
bar and border around the launcher.

GPUI's default quit mode quits the app when its last window closes on
every system but macOS. The launcher closes its window on every hide
(ADR 2), so on Linux the app quit after the first hide.

## Decision

**The session.** `LinuxSession` (`linux/session.rs`) holds what the
desktop session offers the process. It is built once at start, and its
fields are facts or usable handles, not feature switches. No Linux code
outside it reads the desktop session's environment. Its first field,
`display`, is the display server GPUI connected to, which the app takes
from `App::compositor_name()`.

**One selection point.** `linux::build(&LinuxSession, &PlatformSinks)`
builds the Linux `Platform` and `MainThreadPlatform` and is the only place
that chooses a Linux implementation. An implementation that depends on
the session has `fn from_session(&LinuxSession) -> Option<Self>`, and
its `Some` holds what it checked. `Features` stays separate from the
session: it follows from the chosen services, never from session fields.

**Value, split or chain.** A Linux service meets a difference between
desktops in one of three ways, named in its module doc. A value: only
data differs, computed once in `linux::build`. A split: behaviour
differs, one implementation per mechanism, the first `from_session` that
returns `Some` wins, in the order standard, desktop-specific,
unsupported. A chain: a fallback only known at call time, at most two
steps in one method, each its own function. Never a branch on
`XDG_CURRENT_DESKTOP` or a desktop name (except where a specification
defines it, and in logs), never a read of the session's environment
outside `linux/session.rs`, never a check outside a `from_session`,
never a `Features` field set from the session, and never a trait whose
implementations copy a method that does not differ between them. A chain
that would get a third step, an implementation that would copy a
sibling's method, or a value that would need code is looked at again
before it lands. `docs/development.md` keeps the table of the services
and their way.

**`NativeWindow` split by purpose.** `Screens` holds the screens and
the cursor, `OverlayWindow` the launcher window, `AppActivation` the
app's active state and activation policy, and `AuxiliaryWindow` the
calls on the titled windows. Each reads the raw handle of a window
through its own `handle_of`. On macOS they are `MacScreens`,
`MacPanelOverlay`, `MacAppActivation` and `MacAuxiliaryWindow`, with the
AppKit calls `MacWindow` made.

**The overlay.** An `OverlayWindow` implementation describes its window
with GPUI-free values: `OverlayCreation` (`Popup` or `Dialog`) says how
it opens, and `place` answers `Placed::Done` when the platform placed
the window itself or `Placed::ResizeTo` when the app sizes it through
GPUI. `crates/torchsnap-app/src/shell/overlay.rs` is the one translation
into GPUI and holds no overlay behaviour of its own. The names of the
implementations end in `Overlay`.

**Wayland.** On a Wayland session the launcher is a `DialogOverlay`: a
`WindowKind::Dialog` window without a parent, opened shown and focused,
which the compositor places. Its work area is the window's display
without the 32 logical pixels of GNOME's top bar. Until GPUI knows the
window's display, the fit takes the tallest display GPUI knows; when the
window's display turns out to have a lower work area, the registry places
the dialog again.

**X11.** On an X11 session the launcher is an `X11Overlay`
(`linux/x11_overlay.rs`). It opens the window as `OverlayCreation::Dialog`
too. The app computes the frame of ADR 11, centred horizontally on the
work area with the card a quarter of the work area's height below its
top, and calls `place`. `X11Overlay::place` moves the window to the
frame's origin with `ConfigureWindow` on its own x11rb connection, using
the window id of the raw handle, and returns `Placed::ResizeTo` so GPUI
sizes the window. It returns only once the window's top left corner is at
the target on the screen, or after 100 ms, and only then does GPUI resize
the window.

`X11Overlay::work_area` is the monitor under the pointer (RandR monitors,
primary first when the pointer is on none), cut to the `_NET_WORKAREA`
rectangle of the current desktop where the two overlap. Without that
property, or when it does not overlap the monitor, it is the whole
monitor. The overlay hands the app logical pixels with the y axis
mirrored at 0, so that `y` grows upwards as it does for the frames of
macOS, and converts back in `place`. The scale is the width of the X
screen in pixels divided by the width of GPUI's display, measured by each
`work_area` call.

**No frame on Linux.** The launcher's options set `window_decorations` to
`Client` on Linux and leave it unset on macOS. The other windows set
`Client` in `shell/chrome.rs` (ADR 67).

**Quit mode.** The app sets GPUI's quit mode `Explicit` on every system.
It quits only when asked to.

**Portals.** No portal is checked at start. A value a portal delivers is
an observable state with a default, filled by a background thread when
the portal answers. The icon theme is read this way
(`linux/icon_theme.rs`). The crate is `ashpd` 0.13.

## Consequences

- `linux::build` builds the Linux `Platform` and `MainThreadPlatform`
  from the session. Of the main-thread services, Linux has its own
  `OverlayWindow`, `AuxiliaryWindow` (`LinuxAuxiliaryWindow`, whose calls
  succeed and do nothing) and tray (`LinuxTray`); the others are the
  unsupported ones.
- On macOS the launcher opens, places and shows through the same AppKit
  calls as before, and registers no refit.
- In the GNOME VM (GNOME Shell 51, Fedora 45) the dialog opened centred,
  with the keyboard focus, also above a full-screen app, and closed when
  another window took the focus. It was tried at scale 1, 1.5 and 2 and
  with one display only.
- Without a compositor the launcher on X11 has no title bar and no border
  either: `_MOTIF_WM_HINTS` is `0x2, 0, 0, 0, 0` and `_NET_FRAME_EXTENTS`
  is 0, 0, 0, 0, as with a compositor. It is placed like the one with a
  compositor. Its transparent area is opaque black, although the window
  has a 32-bit visual.
- On XFCE without a compositor, a launcher whose move `place` did not
  wait for stayed at the position GPUI created it at (2, 27) in 5 of 8
  runs. With the wait it was centred in 8 of 8 runs.
- Tried in the VMs on 2026-12-11: on XFCE (X11, compositor on) the
  launcher is centred horizontally with the card at 290 px, which is 27 px
  for the panel plus a quarter of the 1053 px work area, with no title bar
  and `_MOTIF_WM_HINTS` set to no decorations. On KDE (Wayland) it has no
  title bar and KWin keeps the position. On GNOME (Wayland) it is centred
  without a frame. In XFCE and KDE the launcher has a taskbar entry.
  Several monitors and a scale other than 1 on X11 were not tried.
