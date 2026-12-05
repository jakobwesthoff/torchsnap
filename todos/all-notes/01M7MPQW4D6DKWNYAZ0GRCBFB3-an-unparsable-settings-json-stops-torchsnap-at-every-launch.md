---
title: "An unparsable settings.json stops Torchsnap at every launch"
kind: bug
component: backend
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, config, error-handling]
---
# An unparsable settings.json stops Torchsnap at every launch

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O3-1, at `542da996`). A `settings.json` that does not parse as a flat JSON object makes Torchsnap exit with code 1 at every launch, with no window, dialog or tray icon. The Tauri build loaded such a file as empty settings and kept running.

## Problem

`crates/torchsnap-core/src/settings/store.rs`, `FileSettingsStore::open` (around lines 85-96), refuses the file (`read_entries`, around 135-143); its doc gives the reason: the next save would overwrite it, and that is not done silently. `open_settings` (`crates/torchsnap-app/src/adapters/core.rs`, around 106-136) propagates the error, core start returns it (around 200-206), `AppStart::core` logs "the core did not start" and `main.rs` exits 1. Tauri baseline: tauri-plugin-store 2.5.0 `StoreBuilder::build_inner` did `let _ = store_inner.load();`, so a parse error gave an empty store. Read in the code (2026-11-17).

## Impact

A stray comma from a hand edit (the docs and `tools/bench-memory` edit this file with jq), a half-written file after a power loss (`write_file` never fsyncs before the rename) or the concurrent-save race leaves a Mac where Torchsnap does not open and nothing says why or what to delete.

## Suggested fix

On a parse failure, move the file aside (`settings.json.broken-<timestamp>`), start on defaults, and tell the user once (launcher notice or alert) where the old file went. That keeps "never overwrite silently" and the app usable. Also fsync the staging file before the rename in `write_file`.

## Test

Core: write `{ "a": 1,` to settings.json; `open_settings` returns Ok with defaults and a `settings.json.broken-*` sibling holding the original bytes. App start with an unparsable store still returns true.

## Relations

- Relates to: [Concurrent settings saves can corrupt settings.json](01M7MPQW1357CFKJ663CA530AX-concurrent-settings-saves-can-corrupt-settings-json.md), one way such a file comes about
