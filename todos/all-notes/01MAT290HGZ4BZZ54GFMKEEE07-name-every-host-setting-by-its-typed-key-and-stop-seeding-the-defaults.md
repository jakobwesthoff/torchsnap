---
title: "Name every host setting by its typed key and stop seeding the defaults the Tauri build wrote"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification, config]
---
# Name every host setting by its typed key and stop seeding the defaults the Tauri build wrote

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code at `24206be76`, not tried. `crates/torchsnap-base/src/settings/keys.rs` calls itself the one table of the host's own keys, with a typed key, a default and a non-panicking `read` per setting. Several keys are written a second time as strings elsewhere, one key is missing from the table, and the start still seeds seven defaults for a reason that no longer exists.

## What is there now

- Raw key constants beside the typed keys: `LAUNCHER_SETTINGS_KEY = "global_shortcut"` in `crates/torchsnap-gadget-services/src/host_api/shortcuts.rs`, `SHORTCUT_KEY = "global_shortcut"` in `crates/torchsnap-app/src/windows/welcome/mod.rs`, `AUTOMATIC_CHECKS_KEY`, `LAST_CHECK_KEY` and `SKIPPED_VERSION_KEY` in `crates/torchsnap-updates/src/state.rs`, and `"global_shortcut"` in the headless example. All these crates depend on `torchsnap-base`.
- `welcome.seen_revision` (`SEEN_REVISION_KEY` in `crates/torchsnap-updates/src/welcome.rs`) has no typed key at all.
- `ensure_start_defaults` in `keys.rs` writes seven keys into the settings file at start. Its doc gives the reason: "the defaults of the keys the Tauri build writes at start-up ... so both builds leave the same file". The Tauri build is gone since 0.17.0, and the test `the_start_defaults_are_those_of_the_tauri_build` pins its list. The snow setting was added without a seed, which is right, and shows that the list has no rule a new setting could follow.
- The one seeded key whose readers depend on the seed is `global_shortcut`: `stored_combo` in `crates/torchsnap-gadget-host/src/lib.rs` and `shortcut` in `windows/welcome/mod.rs` read it raw and take a missing key as "no shortcut". The others are read with the typed default.
- `defaults()` in `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs` lists six defaults again for the settings pages.

## Target

1. Replace the string constants with `<Key>::KEY`, add `WelcomeSeenRevision` to the table.
2. Give the two raw readers of the shortcut `keys::read::<GlobalShortcut>`, then delete `ensure_start_defaults` and its test. If a missing shortcut must keep meaning "none" somewhere, keep the seed for that one key and say so in its doc.
3. Leave `defaults()` as it is unless it is in the way: the test `every_host_page_is_valid_against_the_hosts_keys` catches a missing entry.

About 60 lines go. A new switch is then a key plus a page item.

## Watch out

- A fresh profile's `settings.json` holds fewer keys after step 2. A search for the seeded key names in `tools/` and `just/` finds nothing; check the control tests and torchsnap-docs for a sentence about the file's content before dropping the seeds.
- The watchers that name their key as a raw string (frecency, control channel, console) belong to the todo about the settings notifier and are not part of this.
- `keys_tests.rs` and `host_pages_tests.rs` hold the behaviour.

## Against it

A seeded file shows a user which keys exist. The seed covers seven of the table's keys, so it does that badly.

Effort: small.

## Relations

- Relates to: [Watch a host setting through the store's change stream and its typed key instead of the SettingsNotifier](01M8MK2HFYDRXGMGCKRJEH4ZQ1-watch-a-host-setting-through-the-stores-change-stream-and-its-typed-key.md), which moves the watchers to the typed keys
- Relates to: [Make SettingsInit::apply write only changed keys](01KWG107DYJS3Y4D92NT1YQKQX-make-settingsinit-apply-write-only-changed-keys.md), which the start seeds are one caller of
