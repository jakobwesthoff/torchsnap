---
title: "Make the launcher display work on Linux"
kind: improvement
component: platform
status: blocked
---
# Make the launcher display work on Linux

The GPUI app runs on macOS only. `crates/torchsnap-platform/src/unsupported/` answers every window, tray and hotkey call with `PlatformError::Unsupported`, so there is no Linux launcher yet. The launcher is a transparent, non-activating overlay on macOS (an `NSPanel` behind `NativeWindow` in `crates/torchsnap-platform/src/macos/window.rs`); Linux needs its own implementation of the `NativeWindow` trait and of the tray and hotkey traits, and GPUI's Linux backends have to be tried first. The build of the app on Linux is a separate todo, which this one depends on.

## Proposal

- Test the launcher on Linux (X11 and Wayland).
- Verify that a transparent window works (needs compositor support).
- Check window placement on multi-monitor setups, with monitors of different scale factors. The placement rules of ADR 0072 (the card at a quarter of the work area) have to hold; how GPUI reports monitor geometry and the cursor on X11 and Wayland is untested.
- Investigate Linux-native overlay approaches:
  - Wayland: layer-shell protocol (`zwlr_layer_shell_v1`) for overlay windows that don't steal focus.
  - X11: `_NET_WM_WINDOW_TYPE_DOCK` or override-redirect windows, `_NET_WM_STATE_ABOVE` for always-on-top.
- Tray icon behavior varies by DE (GNOME removed tray, KDE has it, etc.). It may need `libappindicator` or `StatusNotifierItem`. The tray crates (`tray-icon`, `muda`) are in the macOS-only dependency table of `crates/torchsnap-platform/Cargo.toml` today; the Linux build todo covers moving them. Raspberry Pi OS's panel `wf-panel-pi` loads a `tray` widget in its default config (read 2026-10-23, not tried with Torchsnap).
- Global shortcut registration may need `XGrabKey` on X11 or portal-based shortcuts on Wayland.
- No `ActivationPolicy::Accessory` equivalent, so the app appears in the taskbar. Consider minimizing to tray on close.
- The auxiliary windows (settings, console, welcome, update) use native title bars through `TitlebarOptions` (ADR 0074). Check on GNOME that the native bar looks right and that the welcome window, which cannot be closed before it finished, has no usable close button.

## Testing targets

- GNOME on Wayland (Ubuntu default). Mutter has no layer-shell, so the overlay approach above does not apply there.
- labwc on Wayland (Raspberry Pi OS default). A wlroots compositor with layer-shell.
- KDE Plasma on Wayland
- X11 fallback (any DE)

## Relations

- Depends on: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
