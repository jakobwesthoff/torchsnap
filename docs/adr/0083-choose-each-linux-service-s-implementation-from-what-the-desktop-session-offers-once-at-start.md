# 83. Choose each Linux service's implementation from what the desktop session offers, once at start

Date: 2026-12-11

## Status

Accepted

Amends [78. Find the resources of a Linux install in share/torchsnap next to bin, and branch for macOS and Linux only](0078-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-and-branch-for-macos-and-linux-only.md)

Amended by [88. Place the launcher on X11 itself and draw no window manager frame around it on Linux](0088-place-the-launcher-on-x11-itself-and-draw-no-window-manager-frame-around-it-on-linux.md)

## Context

Under ADR 78, `linux/mod.rs` builds the Linux `Platform` from the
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

**GNOME.** On Linux with a display server the launcher is a
`DialogOverlay`: a `WindowKind::Dialog` window without a parent, opened
shown and focused, which the compositor places. Its work area is the
window's display without the 32 logical pixels of GNOME's top bar. Until
GPUI knows the window's display, the fit takes the tallest display GPUI
knows; when the window's display turns out to have a lower work area,
the registry places the dialog again.

**Quit mode.** The app sets GPUI's quit mode `Explicit` on every system.
It quits only when asked to.

**Portals.** No portal is checked at start. A value a portal delivers is
an observable state with a default, filled by a background thread when
the portal answers. The crate is `ashpd` 0.13. The code has neither
yet.

## Consequences

- ADR 78's account of `linux/mod.rs` is replaced: `linux::build` builds
  the Linux `Platform` and `MainThreadPlatform` from the session.
- The only Linux main-thread service that is not the unsupported one is
  `OverlayWindow`. `AuxiliaryWindow` stays unsupported on Linux and logs
  a warning for each titled window it is asked to prepare.
- On macOS the launcher opens, places and shows through the same AppKit
  calls as before, and registers no refit.
- In the GNOME VM (GNOME Shell 51, Fedora 45) the dialog opened centred,
  with the keyboard focus, also above a full-screen app, and closed when
  another window took the focus. It was tried at scale 1, 1.5 and 2 and
  with one display only.
- On X11, `DialogOverlay` is chosen as well and has not been tried.
