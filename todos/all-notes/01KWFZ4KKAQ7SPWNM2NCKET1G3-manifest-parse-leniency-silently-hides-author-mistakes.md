---
title: "Manifest parse leniency silently hides author mistakes"
kind: improvement
component: gadget-host
---
# Manifest parse leniency silently hides author mistakes

Three kinds of author mistake in a gadget manifest still pass the parse and surface later, far from the typo. The rest of the original list is done (ADR 0107): unknown `[permissions]` keys refuse the manifest, unknown keys at the top and in `[gadget]` warn in the gadget's console, and `version` must be a semantic version.

## Problem

Checked against `gadgets/gadget-manifest/src/` on branch `rw-u7` (2026-11-23).

1. Unknown keys inside the tables other than the root, `[gadget]`, `[permissions]` and `[settings-page]` are ignored without a word: `[storage]` (a `[storage.kv]` table), `[storage.sql]` and `[shortcuts.<id>]` entries. A `[schedules.<id>]` table refuses an unknown key since gadget API 0.11, a root `tasks` array is refused with the new form, and `[storage.sql]` alone is the grant of the database (no `sql-storage` key). `Manifest::unknown_keys` in `lib.rs` looks only at the root and `[gadget]`; these were left silent on purpose when the warning came in, so extending it is a decision, not a bug fix.
2. Icon strings without the exact `heroicons:` prefix fall through to the `Asset` path variant (the `GadgetIcon` deserializer in `lib.rs`). A typo like `heroicon:beaker` becomes an asset path. It then surfaces later as a confusing "reading gadget file `heroicon:beaker`" load error, or as a missing icon, depending on the caller.
3. `storage.sql.migrations` entries are documented as "should resolve to a `.sql` text file" (`SqlStorageDef` in `storage.rs`), but only path safety is validated. A manifest pointing a migration at `assets/icon.svg` parses fine and fails later, when the bytes are applied as SQL.

## Impact

Gadget authors lose time debugging sections the parse silently ignored. The SDK's test harness parses with the same code (`testing::start`), so whatever the parse accepts passes a gadget's own tests too.

## Proposal

- Extend the unknown-key warning to the tables of item 1, with the same text (`Manifest::unknown_key_warnings`), if that is wanted.
- Validate icon asset paths end in a known image extension at parse time, so prefix typos are caught with a pointed error.
- Refuse a migration path that does not end in `.sql`, or decide that the name is free.
