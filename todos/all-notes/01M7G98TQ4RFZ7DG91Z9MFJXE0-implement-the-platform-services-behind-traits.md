---
title: "Implement the platform services behind traits"
kind: feature
component: platform
status: blocked
origin: discussion
tags: [gpui-rewrite, macos]
---
# Implement the platform services behind traits

Every OS-specific service the Tauri app got from plugins or Tauri APIs becomes a trait in `torchsnap-platform` with a macOS implementation, a recording fake and an `unsupported` stub, so Linux can follow later and every higher layer is testable without the OS (ARCH D11, section 5.8). LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo. The skeleton step declares all traits and their fakes; this step fills the macOS parts.

## Scope

Packages of PKG section 4.4 (ids as there), with ledger fixes:

- F8a platform base: `Platform` and `PlatformError`; macOS `Hotkeys` (`global-hotkey` registry with replace, pause, resume; reports ids only, the id to handler map lives in `adapters/host_services.rs` behind a mutex and a press runs on the blocking pool, never core code on the main thread), `NativeWindow` (close-button enable, collection behaviour, cursor position, screens, `set_frame`, `show_without_activation`, `prepare_panel`, `deactivate_app` as needed), `SystemAppearance` (Reduce Motion), `SingleInstance`. Also `Opener` (`open_url`, `open_path`, `reveal_path`) and `Clipboard::write_text`, both `Send + Sync` and returning `Result<(), PlatformError>`, because GPUI's own `open_url` swallows errors.
- Single instance: the guard runs first in `main()`, before the application starts; a Unix socket in the data directory (the profile path must stay under the 104-byte `sun_path` limit, test profiles under `mktemp -d /tmp/...`); argv and cwd forwarded; 5 s retry while the primary is busy; a stale or unanswered peer is taken over; overlap with the old Tauri single-instance plugin of an installed 0.16.x is covered by a fake-predecessor test. Second launch without paths shows the launcher, with archive paths forwards them to the install flow.
- F8b key capture: macOS `KeyCapture` from probe PB4's findings (local `NSEvent` monitor, key code to accelerator names such as `KeyA` to `A`, `Digit1` to `1`, F1 to F24, for US and German layouts), with a documented fallback if the monitor fails (ARCH 7.4).
- F8c tray: `tray-icon` and `muda` built inside the run closure, handlers installed once (`LOG/plans/spike-tray.md`); app-level `tray.rs` with today's menu (Open Launcher, Check for Updates..., Settings..., Developer Tools..., Quit Torchsnap), left click toggles, labels from the keymap table, a setter for the update item text, "Developer Tools..." shown only while the dev console setting is on. Fallback if the real click check fails: the objc2 variant of the spike.
- F8d login item: `auto-launch` in LaunchAgent mode, app name `Torchsnap`, the bundle's executable path, so an existing `~/Library/LaunchAgents/Torchsnap.plist` reads as enabled. Test against a temporary LaunchAgents directory and against a plist copy as the Tauri plugin wrote it.
- Discovery (ledger H8): `AppDiscovery`, `SettingsDiscovery`, icon extraction and locale as platform traits that the native gadgets use through traits; the launcher integration test shows an app and a settings pane.
- Process-call exceptions are an explicit `#[expect]` list in the lints (spawn relaunch, osascript and codesign output, `opener.rs` status) with `debug_assert!(!is_main_thread())`.
- Doc notes: `single-instance`, `shortcut-capture`, `tray`, `launch-at-login`, the platform note. Existing Linux todos (`01KPV9HWX9RS2HRDBJCVH1YPWP`, `01M399736658AFGK6XV4AB68WR`, its `...WS` and `...WT` siblings, `01KMH12N6QN7N3MTE2ABQP9ZQ9`) are rewritten to the GPUI platform story at this step (DOCS section 3.3).

## Done when

Automated: the ARCH 9.3 platform list passes on the fakes; single instance tested with two processes on a temporary directory; key-code table tested without a keyboard; menu building and command mapping tested on the fake; login item tests as above.

Person-deferred (collected in `LOG/for-jakob.md`, not merge gates): a real right click on the tray icon shows the menu, "Open Settings" opens the window, "Quit" exits, the icon tints in light and dark menu bars; with the launcher open a left click on the tray icon closes it and it stays closed (else the tray ignores a click shortly after a deactivation dismiss); after Cmd+W on the only open window typing goes to the previously frontmost app (else `NativeWindow::deactivate_app`); the shortcut recorder capture on two keyboard layouts.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the four-crate skeleton and test gates for the GPUI app](01M7G96Y6PP01KB41FF0W9BCY2-build-the-four-crate-skeleton-and-test-gates-for-the-gpui-app.md)
