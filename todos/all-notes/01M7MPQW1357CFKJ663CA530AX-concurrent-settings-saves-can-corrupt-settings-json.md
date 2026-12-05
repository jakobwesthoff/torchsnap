---
title: "Concurrent settings saves can corrupt settings.json"
kind: bug
component: backend
impact: critical
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, config]
---
# Concurrent settings saves can corrupt settings.json

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings O1-1 and O3-2, at `542da996`). Every save of `settings.json` writes the same staging file `settings.json.tmp`, and the only lock against concurrent saves lives in the app's `CoreSettings` adapter. The update machine and three other callers save outside it, on core's blocking pool, at the same time as the settings drain. Two saves can produce a spurious error or a `settings.json` that is not valid JSON, which with the current open rule stops the app from starting.

## Problem

- `crates/torchsnap-core/src/settings/store.rs`, `FileSettingsStore::write_file` (around lines 121-133): serialise, `fs::write(settings.json.tmp)`, `rename`. No lock of its own.
- `crates/torchsnap-app/src/adapters/settings.rs` (around lines 19-24): `CoreSettings` holds `writing: Mutex<()>` for its own writes; its comment names the hazard ("concurrent saves would share the store's one settings.json.tmp").
- Unguarded savers: `crates/torchsnap-core/src/updates/state.rs` `UpdateMachine::store` (around lines 647-652; `updates.lastCheck` after every check around line 528, `updates.skippedVersion` around 606) on the raw `Arc<dyn SettingsStore>` that `update/mod.rs` (around line 63) gets from `adapters::core::started_store`; `gadget_install/store.rs` (around line 27) `strip_gadget_settings`; `welcome.rs` (around line 71) `Finish::store`; `settings/mod.rs` (around line 122) `SettingsInit::apply`.
- Checks run on core's blocking pool (`models/update.rs` via `BlockingPool`), and so does the settings drain.
- ADR 0090 says SettingsModel is the only settings writer; that does not hold. The update keys also never reach the SettingsModel mirror (no notify).

Read in the code (2026-11-17), not reproduced.

## Impact

An automatic update check finishes while the user changes a setting. Both saves open the same temp file with truncation. Mild case: one rename moves the file, the other fails with ENOENT and the user is told "Could not save the settings" for a save that happened. Bad case: A truncates, B truncates and writes a longer body, A writes a shorter body over it, A renames: `settings.json` holds A's JSON followed by B's tail. `FileSettingsStore::open` refuses an unparsable file and the app exits at the next launch (see the related todo on unparsable settings).

## Suggested fix

- Hold a save mutex inside `FileSettingsStore::write_file` across serialise, write and rename, and write to a unique temp name in the same directory (for example `tempfile::NamedTempFile::new_in(dir)` then `persist`). That protects every saver. The adapter's mutex then only groups set, save and notify.
- The update machine's writes reach the mirror through the store's notify.
- Restate ADR 0090's sentence to what holds, for example "the app's only writer; core writes `updates.*` through the same serialised save".

## Test

Core: one `FileSettingsStore`, 8 threads each looping set (alternating long and short values) and save 200 times; every save returns Ok and the final file parses (fails today with ENOENT or a parse error). App: an `UpdateMachine` check concurrent with `CoreSettings::write` on a temp store; both Ok.
