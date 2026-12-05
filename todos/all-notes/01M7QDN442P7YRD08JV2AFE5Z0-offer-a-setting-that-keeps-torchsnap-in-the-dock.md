---
title: "Offer a setting that keeps Torchsnap in the Dock"
kind: feature
component: platform
origin: discussion
tags: [gpui-rewrite, macos, ux]
---
# Offer a setting that keeps Torchsnap in the Dock

Jakob's decision (asqr 2026-11-18, 14:38): Torchsnap offers a setting that keeps it in the Dock, off by default. Today the app is an Accessory app (no Dock icon, no Cmd-Tab entry) and becomes Regular only for 100 ms at start so tiling window managers attach to its windows (`crates/torchsnap-app/src/platform.rs`, `announce_to_window_managers`).

## Decided behaviour

- A switch "Show in Dock" on the General page, off by default. On: the app runs as a Regular app (Dock icon and Cmd-Tab entry, which macOS couples to the Dock); off: Accessory as today. The switch applies at once, without a restart.
- A click on the Dock icon opens the launcher (the application's reopen event).
- The Dock menu offers "Open Launcher" and "Settings", and "Developer Tools" while the developer console is turned on (Jakob's note).
- With the switch on, the start-up Regular phase is not needed; with it off, it stays.

## Done when

The setting exists in the settings schema and on the General page with its reference images, the activation policy follows it at start and when it changes, the reopen event and the Dock menu work as above, tests cover the policy switch through the platform fake, and the CHANGELOG has an Added entry. The real Dock effect is a manual check (the MacWindow manual set, todo 01M7MPP9QT518PYKYYP5AAS01C-test-the-macwindow-effects-that-need-the-screen-or-the-dock.md).

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
