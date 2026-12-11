---
title: "Follow the GNOME animation setting as Reduce motion on Linux"
kind: improvement
component: platform
horizon: someday
origin: discussion
tags: [linux, accessibility]
---
# Follow the GNOME animation setting as Reduce motion on Linux

On Linux the app never reduces motion: the launcher always fades in (80 ms) and out (100 ms), whatever the desktop says. Deferred from the first Linux release by Jakob on 2026-12-10 while discussing the launcher window.

## Goal

The app reads "Reduce motion" through `SystemAppearance` in `crates/torchsnap-platform/src/lib.rs` (`reduce_motion`, `watch_reduce_motion`), held as `Platform::appearance` and applied by `sync_reduce_motion` in `crates/torchsnap-app/src/platform.rs`. macOS answers from `NSWorkspace.accessibilityDisplayShouldReduceMotion` (`crates/torchsnap-platform/src/macos/appearance.rs`). Linux takes the `Unsupported` implementation, which always answers `false` and never calls back. A Linux `SystemAppearance` closes the gap; nothing above the platform crate changes.

## Proposal

- Read GNOME's `org.gnome.desktop.interface` key `enable-animations` (inverted: `false` means reduce motion) through the XDG Settings portal (`ReadOne`), and follow changes through its `SettingChanged` signal. `ashpd` with its `settings` feature is already built on Linux. Not tried.
- Without the portal or the key, answer `false`, as today.

## Open questions

- Whether KDE and XFCE expose an equivalent through the portal.

## Revisit when

The first Linux release has shipped, or a tester asks for it.
