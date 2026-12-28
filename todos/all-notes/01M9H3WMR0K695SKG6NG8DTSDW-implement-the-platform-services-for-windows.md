---
title: "Implement the platform services for Windows"
kind: feature
component: platform
horizon: someday
origin: discussion
tags: [windows]
---
# Implement the platform services for Windows

Every service of `torchsnap-platform` answers `PlatformError::Unsupported` on Windows, as on Linux before its port. `crates/torchsnap-platform/src/lib.rs` declares the traits, `macos/` and `linux/` hold the implementations and `unsupported/` the refusals. The two implementations show per service what a system has to provide; they are the template for the Windows list. The maintainer asked on 2026-12-11 for a todo with what is known, not for research.

## Scope

Windows lacks an implementation of each of these traits: `Opener`, `Clipboard`, `Downloads`, `ApplicationLookup`, `LoginItem`, `SystemAppearance`, `AppDiscovery`, `AppLauncher`, `SystemSettings`, `Icons`, `SystemInfo`, `UserSession`, `DarkMode`, `Trash`, `ScreenSaver`, `DiscDrive` and `BundleInstaller`, and, on the main thread, `Screens`, `OverlayWindow`, `AuxiliaryWindow`, `AppActivation`, `Hotkeys`, `Tray`, `Alerts` and `KeyCapture`. `Resources` needs a layout (see the todo about the install layout), and `SingleInstance` has its own todo. The launcher window, the tray and the global shortcut are in [Make the launcher display work on Windows](01KMH12N6R0MQ94RWAV32ECZDM-make-the-launcher-display-work-on-windows.md). `Features` in `lib.rs` says which settings rows (`dock`, `login_item`, `global_shortcut`) and which system commands (`lock_screen`, `sleep`, `restart`, `shut_down`, `log_out`, `dark_mode`, `trash`, `screen_saver`, `disc_drive`) a platform offers, and has to be set for Windows. The app picks the implementation by target in `crates/torchsnap-app/src/platform.rs`, which has no Windows branch (ADR 0065).

## Done when

Each service has a Windows implementation or a recorded reason why it stays unsupported there.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
