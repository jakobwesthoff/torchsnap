---
title: "Follow the desktop's Reduce motion setting on Linux"
kind: improvement
component: platform
origin: discussion
tags: [linux, accessibility]
---
# Follow the desktop's Reduce motion setting on Linux

On Linux the app never reduces motion: the launcher always fades in (80 ms) and out (100 ms), whatever the desktop says. It was left out of the first Linux release (decided 2026-12-10). That release is out since 0.18.0-beta.2, so this can be built.

## Goal

The app reads "Reduce motion" through `SystemAppearance` in `crates/torchsnap-platform/src/lib.rs` (`reduce_motion`, `watch_reduce_motion`), held as `Platform::appearance` and applied by `sync_reduce_motion` in `crates/torchsnap-app/src/app/platform.rs`. macOS answers from `NSWorkspace.accessibilityDisplayShouldReduceMotion` (`crates/torchsnap-platform/src/macos/appearance.rs`). Linux takes the `Unsupported` implementation, which always answers `false` and never calls back. A Linux `SystemAppearance` closes the gap; nothing above the platform crate changes.

## Proposal

- Read the key `reduced-motion` of the namespace `org.freedesktop.appearance` through the XDG Settings portal (`ReadOne`), and follow changes through its `SettingChanged` signal. The key came with xdg-desktop-portal 1.21; the desktop's portal backend feeds it from its own animation setting (stated for GNOME and KDE by the `mundy` crate's docs, not checked). `crates/torchsnap-platform/src/linux/icon_theme.rs` already reads and follows a setting of this portal through `ashpd`, so the new module can follow its pattern. In the GNOME VM (xdg-desktop-portal 1.22.1, GNOME 51) `ReadOne` answered `uint32 0` on 2026-12-11; the meaning of each value is to be read in the portal's documentation.
- Without the portal or the key, answer `false`, as today.
