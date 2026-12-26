---
title: "Make the launcher display work on Windows"
kind: improvement
component: platform
tags: [windows]
---
# Make the launcher display work on Windows

The app runs on macOS and Linux, not on Windows. `crates/torchsnap-platform/src/unsupported/` answers every window, tray and hotkey call with `PlatformError::Unsupported`, so there is no Windows launcher yet. The launcher is a transparent, non-activating overlay on macOS (an `NSPanel`, `MacPanelOverlay` in `crates/torchsnap-platform/src/macos/overlay.rs`) and has two Linux forms (`linux/overlay.rs`, `linux/x11_overlay.rs`). Windows needs its own implementation of `OverlayWindow`, of the other window traits in `crates/torchsnap-platform/src/lib.rs` (`AuxiliaryWindow`, `AppActivation`, `Screens`) and of the tray and hotkey traits, and GPUI's Windows backend has to be tried first. The 11 portable crates (listed in the `portable` job of `.github/workflows/ci.yml` and in `just check-portable`) are checked on Windows today with `cargo check --tests`; `torchsnap-ui` and `torchsnap-app` are not. Building the app there in CI is a todo of its own, `01M9H3TBDW2X3Y24Y6JWZR2626`.

## Proposal

- Test the launcher on Windows 10 and 11.
- Verify that a transparent window works.
- Check window placement on multi-monitor setups. DPI scaling varies per monitor on Windows. A known failure of the former windowing layer: it converted the logical origin with the scale factor of the monitor the window was on before the move, so the launcher landed off target on a monitor with another factor (read in the tao 0.35.3 source, never reproduced). GPUI's placement path is a different one, so check that a move from a 1.0 to a 2.0 monitor and back lands on the computed spot, with a fixture for the conversion, and on real hardware before closing.
- Investigate a Windows-native non-activating window:
  - `WS_EX_NOACTIVATE` extended window style, which prevents the window from becoming the foreground window when clicked.
  - `WS_EX_TOOLWINDOW`, which hides the window from the taskbar and Alt+Tab.
  - May need raw Win32 API calls similar to the NSPanel approach.
- System tray: the `tray-icon` crate supports Windows, but `torchsnap-platform` lists it (with `muda`) in its macOS-only dependency table (`crates/torchsnap-platform/Cargo.toml`, read 2026-11-20). It moves into a Windows table, and the `Tray` trait gets a Windows implementation.
- Global shortcut: `RegisterHotKey` through the `global-hotkey` crate, a dependency of `torchsnap-platform` on every target, behind a Windows implementation of the `Hotkeys` trait. Test with common conflicts (Win+Space is already taken by the input method).
- Consider `WS_EX_TOPMOST` for always-on-top behavior.
- Test with Windows high-contrast themes.

## Testing targets

- Windows 11 (primary)
- Windows 10 (secondary)
- Multi-monitor with mixed DPI scaling

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
