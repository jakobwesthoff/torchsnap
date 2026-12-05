---
title: "Add visual references for the settings, welcome and update windows"
kind: chore
component: ui
origin: implementation
tags: [gpui-rewrite, testing]
---
# Add visual references for the settings, welcome and update windows

Found on 2026-11-16 by the rw-settingsfix package: the visual tests (`just test-visual`) hold references for the ui component stories and the launcher, but none for whole windows other than the launcher (rw-console adds the console's). Settings (each page), the welcome window and the update window are therefore pinned only by layout and architecture tests; the switch of every window to Inter (77d52a7b) could not be compared against a reference, and Jakob's report of a settings row whose wrapping description overflowed (fixed in 1b62af86) was never visible to a test.

## Scope

Window-level references, light and dark, for Settings (General, Gadgets, one built-in gadget page, a WASM gadget page with its install review if practical), the welcome pages and the update window's phases (available, downloading, failed, ready), drawn at a fixed size with fake models (`crates/torchsnap-app/src/test_support`) and a fixed clock. Reuse the screenshot harness in `crates/torchsnap-ui/src/test_support/`.

## Done when

`just test-visual` renders those windows and compares them with tracked references, and the references were looked at in both appearances when they were made.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
