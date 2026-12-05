# 112. Migrate old settings keys while the settings file is read

Date: 2026-12-01

## Status

Accepted

## Context

Torchsnap 0.16 stored its settings in `settings.json` under camelCase keys:
host keys such as `globalShortcut` and `updates.automaticChecks`, and gadget
keys below `gadgets.<id>.` such as `retentionDays` of the calculator and the
clipboard, `bringToFrontOnPaste`, `heuristicEnabled`, `historyEnabled` and
`manualToken`. All JSON of the app is snake_case now, so the keys of the
file are too. A profile written by 0.16 must keep its values.

## Decision

- **Names.** Every key segment is snake_case and the dotted prefixes stay:
  `global_shortcut`, `control_channel.enabled`, `updates.automatic_checks`,
  `website_metadata.cache_ttl_days`, `gadgets.calculator.retention_days`.
- **One area for the old names.** The folder `migrations/` of
  `torchsnap-settings` holds one routine per migration, each in its own
  file named by the version it upgrades from and what it renames:
  `host_keys_0_16` for the host's keys, `gadget_keys_0_16` for the keys of
  the bundled gadgets. Nothing else in the store knows an old name.
- **When they run.** `read_entries`, which `FileSettingsStore::open`,
  `open_or_recover` and `reload` read through, runs every routine in the
  order of the `MIGRATIONS` list over the entries before it returns them.
  The old names leave the file with the next save.
- **A routine renames and leaves migrated entries alone.** When the new key
  already holds a value, that value stays and the old key is dropped.
- **Removing a routine** is deleting its file, its `mod` line and its line
  in `MIGRATIONS`.
- **Tests.** Each routine has tests of its own: an old file in and the new
  file out, a migrated file left alone, a value under the new name winning.
  The store's tests cover `open`, `open_or_recover` and `reload`. The app's
  test of a real 0.16 profile checks that every value survives under its
  new name.

## Consequences

A downgrade to 0.16 after a save by this version finds none of the renamed
keys and reads their defaults.
