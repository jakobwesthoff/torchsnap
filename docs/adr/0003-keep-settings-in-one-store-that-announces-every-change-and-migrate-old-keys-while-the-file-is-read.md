# 3. Keep settings in one store that announces every change, and migrate old keys while the file is read

Date: 2026-03-24

## Status

Accepted

Amended by [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md): the TypeScript settings layer and its events between windows are gone, and the Rust store stays.

Amended by [39. Cross threads through a main-thread queue, reach core through one port per model and run blocking calls on core's pools](0039-cross-threads-through-a-main-thread-queue-reach-core-through-one-port-per-model-and-run-blocking-calls-on-core-s-pools.md): only `SettingsModel` writes the user's changes, 150 ms after the last one, through one ordered writer.

Amended by [72. Give the gadgets of Torchsnap ids under its domain and move their state to the new ids once at start](0072-give-the-gadgets-of-torchsnap-ids-under-its-domain-and-move-their-state-to-the-new-ids-once-at-start.md): the settings of renamed gadgets move to the new ids at start, outside `migrations/`.

## Context

Settings changed in one window, such as the global shortcut, must reach the
launcher and every other window and subsystem that depends on them. Torchsnap
0.16 stored them under camelCase keys. All JSON of the app is snake_case now,
so the keys of the file are too, and a profile written by 0.16 must keep its
values.

## Decision

**One store, one file.** `settings.json` is one flat JSON object whose keys
are dotted names such as `control_channel.enabled` or
`gadgets.<id>.<key>`. `FileSettingsStore` in `torchsnap_base::settings` reads and
writes it behind the `SettingsStore` trait (`get`, `set`, `delete`, `keys`,
`entries`, `save`, `announce`, `subscribe`), so a test can hand in another
store. The file is the single source of truth. `keys` is the one table of the
host's own typed keys: a key has a name, a value type and the value it has
while unset, and a missing key or a value of the wrong type reads as that
default.

**A change is announced.** After a write, `announce` sends a `SettingChange`
with the key and its new value to every subscriber of the store, and
`SettingsNotifier` keeps one `tokio::sync::watch` channel per full key for
the subsystems that follow a single key. The ordered writer through which
the app's settings model saves is part of ADR 39.

**Key names.** Every key segment is snake_case and the dotted prefixes stay:
`global_shortcut`, `updates.automatic_checks`,
`website_metadata.cache_ttl_days`, `gadgets.calculator.retention_days`.

**Old names are renamed while the file is read.** The folder `migrations/`
of `torchsnap_base::settings` holds one routine per migration, each in a file named
by the version it upgrades from and what it renames: `host_keys_0_16` for the
host's keys and `gadget_keys_0_16` for the keys of the bundled gadgets. Nothing
else in the store knows an old name. `read_entries`, which
`FileSettingsStore::open`, `open_or_recover` and `reload` read through, runs
every routine in the order of the `MIGRATIONS` list over the entries before it
returns them. The old names leave the file with the next save. A routine
renames and leaves migrated entries alone: when the new key already holds a
value, that value stays and the old key is dropped. Removing a routine means
deleting its file, its `mod` line and its line in `MIGRATIONS`.

## Consequences

A downgrade to 0.16 after a save by this version finds none of the renamed
keys and reads their defaults.
