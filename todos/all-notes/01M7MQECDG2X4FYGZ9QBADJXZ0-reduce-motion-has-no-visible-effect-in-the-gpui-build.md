---
title: "Reduce Motion has no visible effect in the GPUI build"
kind: bug
component: platform
origin: request
tags: [gpui-rewrite, accessibility, macos]
---
# Reduce Motion has no visible effect in the GPUI build

Jakob reported it on 2026-11-17 in his checks of the release bundle built from gpui-rewrite (asqr 01M7MNTJ8E9CCWDS36KMPTW609, answered 13:22). With System Settings > Accessibility > Motion > Reduce Motion switched on, nothing changed in the GPUI build ("es hat leider gar nichts geändert"). He also noticed that the switches in macOS's own dialogs kept animating, so the switch is a weak probe; the launcher fade is the better one.

## Where

`crates/torchsnap-platform/src/macos/appearance.rs:15` reads `NSWorkspace.accessibilityDisplayShouldReduceMotion`; `crates/torchsnap-app/src/platform.rs:115` and `:126` (`apply_reduce_motion`, `sync_reduce_motion`) put it into the theme, called from `crates/torchsnap-app/src/start.rs:101`. Unverified: whether it is read only at start, so a change while the app runs is never seen; whether the launcher fade (ADR 0097), the switch (`controls/switch.rs`) and the other animations all consult `Theme::reduce_motion`.

## Suggested approach

Check whether the setting is observed live (`NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`) and add it if not, with a platform test. Then with the app restarted after switching the setting on, see whether the launcher still fades: that separates "not read" from "read only at start".

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
