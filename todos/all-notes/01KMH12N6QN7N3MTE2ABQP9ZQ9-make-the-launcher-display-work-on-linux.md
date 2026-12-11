---
title: "Make the launcher display work on Linux"
kind: improvement
component: platform
---
# Make the launcher display work on Linux

The GPUI app runs on macOS only. `crates/torchsnap-platform/src/unsupported/` answers every window call with `PlatformError::Unsupported`, so there is no Linux launcher yet. The launcher is a transparent, non-activating overlay on macOS (an `NSPanel` behind `NativeWindow` in `crates/torchsnap-platform/src/macos/window.rs`); on Linux the launcher asks GPUI for `WindowKind::PopUp`, `focus: false`, transparent (`crates/torchsnap-app/src/windows/launcher/window.rs`, around line 52), and `NativeWindow` has no Linux implementation (`screens()` is empty, `cursor()` is (0, 0)). The first target is GNOME on Wayland, tried in the Fedora VM of the plan.

## Decisions

- 2026-12-10, Jakob: Wayland first, X11 gets no work of its own in the first Linux release and is tested with XFCE in step 2.
- 2026-12-10, Jakob: the first Linux release has no tray. Settings and Quit are launcher commands, and a further start of the app opens the launcher and brings it to the front.

## Proposal

- Place the launcher on the monitor under the cursor, show it, take focus, keep it on top, hide it on focus loss. GPUI's `on_focus_lost` and `observe_window_activation` do the hiding (`crates/torchsnap-app/src/windows/launcher/mod.rs`, around lines 496 and 579). They are untried on Linux.
- GNOME on Wayland: Mutter has no layer-shell, so the overlay approach is a PopUp or a normal window plus xdg-activation, which GPUI binds in its Wayland client. A Wayland window cannot place itself, so placement under the cursor needs another method, which GNOME decides.
- Verify that a transparent window works (needs compositor support).
- Check window placement on multi-monitor setups, with monitors of different scale factors. The placement rules of ADR 0011 (the card at a quarter of the work area) have to hold; how GPUI reports monitor geometry and the cursor on X11 and Wayland is untested.
- The auxiliary windows (settings, console, welcome, update) use native title bars through `TitlebarOptions` (ADR 0002). Check on GNOME that the native bar looks right and that the welcome window, which cannot be closed before it finished, has no usable close button.
- Step 2: GPUI has `WindowKind::LayerShell` under its `wayland` feature, for KDE Plasma and wlroots compositors. On X11 a PopUp is an override-redirect window, where focus and stacking differ again.

## Focus on Wayland

The launcher is shown in three ways on Linux: by the global shortcut, by a further start of the app (the single-instance forward) and by a custom keyboard shortcut that runs the executable. In each case the running instance must take the keyboard focus, which Mutter grants only with an `xdg_activation_v1` token from a recent user action. Read in the GPUI 0.3.0 source on 2026-12-10, not tried:

- GPUI takes a token only from its own environment at start, for its first window (`take_startup_activation_token_from_environment` in `gpui_platform_linux-0.3.0/src/linux/wayland/client.rs`).
- `Window::activate` asks for a fresh token of its own (`wayland/window.rs`, `fn activate`). Without a recent input in the app, its own comment says, KWin and Mutter only mark the window as demanding attention.
- GPUI has no call that activates a window with a token from outside. A token forwarded by a second start, or handed over by the GlobalShortcuts portal's `Activated` signal (not checked), cannot reach the window without a change to GPUI.

Tried in the GNOME 50 VM on 2026-12-10 with the settings window (the launcher does not open on Linux yet), opened through the control socket and through a custom keyboard shortcut while Text Editor had the focus. Focus was judged by where typed letters landed:

- A window mapped anew takes the keyboard focus without a token, from the socket and from the shortcut alike (7 of 7 runs, one earlier run kept the focus in the editor).
- An existing window that the app raises gets neither raise nor focus, and GNOME shows no "ready" notification. GPUI's own token request in `activate` does nothing here.
- The process a custom keyboard shortcut starts has no `XDG_ACTIVATION_TOKEN` and no `DESKTOP_STARTUP_ID` in its environment, so there is no token to forward.

The launcher already closes its window on hide (`fade::close_faded` in `session.rs`, `hide_window`) and opens a new one on `show`, so it is the case that works. No GPUI change is needed for the launcher. Not tried: KDE, and the other windows when they are open behind another app (they stay behind; Settings from the launcher is the case to check).

## Testing targets

- GNOME on Wayland (the Fedora VM). First.
- XFCE on X11, KDE Plasma on Wayland. Step 2.
- labwc on Wayland (Raspberry Pi OS default), a wlroots compositor with layer-shell. Later.

## Done when

- On the Fedora GNOME VM the launcher shows on the active monitor, takes focus and hides when it loses focus.
- The built-in commands "Quit Torchsnap" and "Settings" (`crates/torchsnap-builtin-gadgets/src/commands.rs`) work from the launcher.
- A second start of the app shows the launcher in front (needs the single-instance todo).

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
