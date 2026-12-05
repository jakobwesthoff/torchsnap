---
title: "A failed settings save is shown only for shortcut fields"
kind: bug
component: ui
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling, ux]
---
# A failed settings save is shown only for shortcut fields

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S2-1, at `542da996`). When writing `settings.json` fails, only the shortcut section tells the user. Every other setting (General, mascot, frecency, gadget settings, update checks) fails silently while the window keeps showing the new value as if it were saved.

## Problem

`crates/torchsnap-app/src/models/settings.rs`, `drain_finished` (around line 226-246), logs `saving the settings failed` and emits `SettingsSaveFailed { error, keys }`. The only subscriber is `crates/torchsnap-app/src/shared/shortcut_section.rs` (around line 127). No window or page listens otherwise. Read in the code, not reproduced (2026-11-17).

The architecture plan keeps the mirror on failure and relies on the next successful drain to save the values. Nothing tells the user meanwhile. If the cause persists, `flush_blocking` at quit (`app_state.rs`, around line 104) fails too and the values are lost.

## Impact

Disk full, a read-only Application Support directory or a clash on `settings.json.tmp` (see the related todo on concurrent saves): the user switches frecency off, sees it applied, restarts, and the setting is back. The only trace is a line in the app log.

## Suggested fix

One app-level subscriber to `SettingsSaveFailed` shows a banner in the settings window ("Could not save the settings: <detail>") for any key, and a launcher notice when no settings window is open. A new `SettingsSaved` event after the next successful drain clears it. The shortcut section keeps its own per-field message.

## Test

`SettingsModel` with `FakeSettings` whose write fails (`crates/torchsnap-app/src/test_support/settings.rs`, around line 142): change a General setting and assert the banner shows; let the next write succeed and assert the banner clears.
