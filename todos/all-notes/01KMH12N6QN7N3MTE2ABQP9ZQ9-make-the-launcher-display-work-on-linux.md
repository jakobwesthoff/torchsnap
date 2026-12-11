---
title: "Make the launcher display work on Linux"
kind: improvement
component: platform
tags: [linux]
---
# Make the launcher display work on Linux

The GPUI app runs on macOS only. `crates/torchsnap-platform/src/unsupported/` answers every window call with `PlatformError::Unsupported`, so there is no Linux launcher yet. The launcher is a transparent, non-activating overlay on macOS (an `NSPanel` behind `NativeWindow` in `crates/torchsnap-platform/src/macos/window.rs`); on Linux the launcher asks GPUI for `WindowKind::PopUp`, `focus: false`, transparent (`crates/torchsnap-app/src/windows/launcher/window.rs`, around line 52), and `NativeWindow` has no Linux implementation (`screens()` is empty, `cursor()` is (0, 0)). The first target is GNOME on Wayland, tried in the Fedora VM of the plan.

## Decisions

- 2026-12-10, Jakob: Wayland first, X11 gets no work of its own in the first Linux release and is tested with XFCE in step 2.
- 2026-12-10, Jakob: the first Linux release has no tray. Settings and Quit are launcher commands, and a further start of the app opens the launcher and brings it to the front.
- 2026-12-10, Jakob: on GNOME the launcher is a plain transparent Wayland window (`xdg_toplevel`) without a title bar. It draws its card, rounded corners and shadow into the window itself, as on macOS; GNOME draws nothing for a window that decorates itself. It closes when it loses the focus and opens anew on every show, as it does today.
- 2026-12-10, Jakob: the global shortcut in this release is a keyboard shortcut the user defines in the desktop, running `torchsnap`. A second start without arguments toggles the launcher ("Guard the single instance on Linux and forward the launch"). No in-app shortcut ("Register the global shortcut on Wayland through the GlobalShortcuts portal" is parked).
- 2026-12-10, Jakob: accepted on GNOME and named in the user docs: GNOME chooses the position, so the placement of ADR 0011 (the card at a quarter of the work area, on the monitor under the cursor) does not hold there; the launcher shows in Alt-Tab while it is open; it probably does not cover a full-screen app. Jakob expects GNOME to centre it on the active monitor; the VM checks below confirm or refute it.
- 2026-12-10, Jakob: layer-shell for KDE Plasma and the other compositors that offer it comes after the first Linux test build, in "Show the launcher through layer-shell where the compositor offers it", after an architecture discussion.

## What GPUI 0.3.0 and GNOME offer

Read in the GPUI 0.3.0 source on 2026-12-10 (`gpui-0.3.0` and `gpui_platform_linux-0.3.0` in the cargo registry), not built:

- `WindowKind::PopUp` is a plain `xdg_toplevel` on Wayland (`wayland/window.rs`: "All other WindowKinds result in a regular xdg surface"), and an override-redirect window with `_NET_WM_WINDOW_TYPE_NOTIFICATION` on X11 (`x11/window.rs`). Its doc comment "appears above all other windows" is not implemented on Wayland.
- No option for always-on-top, skip-taskbar or sticky, on either backend; `xdg_toplevel` has no such request. A Wayland toplevel cannot place itself, and `display_id` selects an output only for a layer-shell surface (`wayland/client.rs`).
- Mutter's `src/core/place.c` (read through a summary, not by line): dialogs and splash screens are centred; normal windows only with the gsetting `org.gnome.mutter center-new-windows`, otherwise first fit, then cascade. If the VM shows a poor position, `WindowKind::Dialog` without a parent is the cheap thing to try; whether GNOME centres it without a parent is untested.

## Proposal

- Keep the window as it is, without the `NativeWindow` placement on Linux, and let it take the focus there. The app picks platform code in one place, `mod native` in `crates/torchsnap-app/src/platform.rs`, so a per-platform difference in the window options goes there or behind a platform trait, not into a `cfg` in the launcher.
- Hide on focus loss through GPUI's `on_focus_lost` and `observe_window_activation` (`crates/torchsnap-app/src/windows/launcher/mod.rs`, around lines 496 and 579), untried on Linux.
- `prepare_auxiliary` and `sync_close_button` (`crates/torchsnap-app/src/shell/present.rs` and `registry.rs`) log an unsupported warning from `MainThreadPlatform::unsupported()` on every call on Linux, for every auxiliary window; with the Linux window service they should go quiet there.

## Focus on Wayland

The launcher is shown in two ways on Linux in this release: by a further start of the app (the single-instance forward) and by the desktop's keyboard shortcut that runs the executable, which is the same path. In each case the running instance must take the keyboard focus, which Mutter grants only with an `xdg_activation_v1` token from a recent user action. Read in the GPUI 0.3.0 source on 2026-12-10, not tried:

- GPUI takes a token only from its own environment at start, for its first window (`take_startup_activation_token_from_environment` in `gpui_platform_linux-0.3.0/src/linux/wayland/client.rs`).
- `Window::activate` asks for a fresh token of its own (`wayland/window.rs`, `fn activate`). Without a recent input in the app, its own comment says, KWin and Mutter only mark the window as demanding attention.
- GPUI has no call that activates a window with a token from outside. A token forwarded by a second start, or handed over by the GlobalShortcuts portal's `Activated` signal (an optional field there), cannot reach the window without a change to GPUI.

Tried in the GNOME 50 VM on 2026-12-10 with the settings window (the launcher does not open on Linux yet), opened through the control socket and through a custom keyboard shortcut while Text Editor had the focus. Focus was judged by where typed letters landed:

- A window mapped anew takes the keyboard focus without a token, from the socket and from the shortcut alike (7 of 7 runs, one earlier run kept the focus in the editor).
- An existing window that the app raises gets neither raise nor focus, and GNOME shows no "ready" notification. GPUI's own token request in `activate` does nothing here.
- The process a custom keyboard shortcut starts has no `XDG_ACTIVATION_TOKEN` and no `DESKTOP_STARTUP_ID` in its environment, so there is no token to forward.

The launcher already closes its window on hide (`fade::close_faded` in `session.rs`, `hide_window`) and opens a new one on `show`, so it is the case that works. No GPUI change is needed for the launcher. Not tried: KDE, and the other windows when they are open behind another app (they stay behind; Settings from the launcher is the case to check).

## Checks in the GNOME VM

- Where GNOME places the launcher, with one monitor and with two (Jakob expects the centre of the active one).
- The transparent window shows the card and its shadow, nothing around it.
- Behaviour while a full-screen app has the focus.
- The launcher closes when it loses the focus.
- At scale 1, 2 and a fractional scale (plan decision on HiDPI).

## Testing targets

- GNOME on Wayland (the Fedora VM). First.
- XFCE on X11. Step 2; there `PopUp` is an override-redirect window, where focus and stacking differ.
- KDE Plasma on Wayland and labwc (Raspberry Pi OS default) with layer-shell: the layer-shell todo.

## Done when

- On the Fedora GNOME VM the launcher opens with the focus where GNOME places it and closes when it loses the focus; the checks above are recorded here or in the docs.
- The built-in commands "Quit Torchsnap" and "Settings" (`crates/torchsnap-builtin-gadgets/src/commands.rs`) work from the launcher.
- The desktop's keyboard shortcut running `torchsnap` toggles the launcher (needs the single-instance todo).
- The user docs name the GNOME limits above and how to set up the shortcut.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
