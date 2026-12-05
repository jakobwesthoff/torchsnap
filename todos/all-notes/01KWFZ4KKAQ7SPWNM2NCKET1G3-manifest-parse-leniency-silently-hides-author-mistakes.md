---
title: "Manifest parse leniency silently hides author mistakes"
kind: improvement
component: gadget-host
---
# Manifest parse leniency silently hides author mistakes

Three kinds of author mistake in a gadget manifest still pass the parse and surface later, far from the typo. The rest of the original list is done (ADR 0009): unknown `[permissions]` keys refuse the manifest, unknown keys at the top and in `[gadget]` warn in the gadget's console, and `version` must be a semantic version.

## Problem

Checked against `gadgets/gadget-manifest/src/` on branch `rw-u7` (2026-11-23).

1. Unknown keys inside the tables other than the root, `[gadget]`, `[permissions]` and `[settings-page]` are ignored without a word: `[storage]` (a `[storage.kv]` table), `[storage.sql]` and `[shortcuts.<id>]` entries. `[schedules]` and `[[tasks]]` are no longer tables of the manifest: the manifest is refused by name with a text that points to `Sub::every` (`ManifestError::PeriodicWorkMoved`). `[storage.sql]` alone is the grant of the database (no `sql-storage` key). `Manifest::unknown_keys` in `lib.rs` looks only at the root and `[gadget]`; these were left silent on purpose when the warning came in, so extending it is a decision, not a bug fix.
2. Icon strings without the exact `heroicons:` prefix fall through to the `Asset` path variant (the `GadgetIcon` deserializer in `lib.rs`). A typo like `heroicon:beaker` becomes an asset path. It then surfaces later as a confusing "reading gadget file `heroicon:beaker`" load error, or as a missing icon, depending on the caller.
3. `storage.sql.migrations` entries are documented as "should resolve to a `.sql` text file" (`SqlStorageDef` in `storage.rs`), but only path safety is validated. A manifest pointing a migration at `assets/icon.svg` parses fine and fails later, when the bytes are applied as SQL.

## Impact

Gadget authors lose time debugging sections the parse silently ignored. The SDK's test harness parses with the same code (`testing::start`), so whatever the parse accepts passes a gadget's own tests too.

## Proposal

- Extend the unknown-key warning to the tables of item 1, with the same text (`Manifest::unknown_key_warnings`), if that is wanted.
- Validate icon asset paths end in a known image extension at parse time, so prefix typos are caught with a pointed error.
- Refuse a migration path that does not end in `.sql`, or decide that the name is free.

## Also found by Fable

Added in the simplification review of 2026-11-29. The proposal above extends the warning to more tables. I would go the other way and remove the warning.

A manifest key the host does not know is treated in three ways today, depending on its table: refused (`[permissions]`, `[settings-page]`, a `[gadget] prefixes` key, and `[schedules]` and `[[tasks]]` by name), warned about (the root and `[gadget]`, through `Manifest::unknown_keys`, `gadgets/gadget-manifest/src/lib.rs`, the `unknown_keys` field, `unknown_key_warnings` and `unknown_keys()`, around lines 113, 422 and 597), or ignored (`[storage]`, `[storage.sql]`, `[shortcuts.<id>]`). A second warning of the same kind holds a `[storage.sql] max-size` past the host's cap to the cap instead of refusing it (`storage.rs`, `max_size_past_the_cap` around line 73, and `Manifest::max_size_warning`, `lib.rs` around line 434), "so a gadget keeps working when the cap moves".

The warnings have their own channel with three consumers that each have to remember to print them: the host's loader (`crates/torchsnap-core/src/gadget_loader.rs`, around lines 282-284), the author tool (`tools/gadget-tool/src/lib.rs`, around lines 86-87 and 139-140) and the SDK's test harness (`gadgets/gadget-sdk/src/testing/driver.rs:93-95`).

The reason for tolerating an unknown key was a manifest written for a newer host. That case is gone: a manifest that declares another `api` is judged by its header alone ("nothing past the header is read for it", `Manifest::parse`), and before 1.0 every minor is a hard cut (ADR 0026). So a manifest that reaches the full parse is for this host's API, and a key this host does not know in it is a typo.

Proposal: one rule for every table, refuse (`deny_unknown_fields`), with the key and the table named. Refuse a `max-size` past the cap with the cap named. Delete `unknown_keys`, `unknown_key_warnings`, `max_size_warning`, `max_size_past_the_cap` and the three consumers' printing. Item 1 of this todo is then solved by the same rule. ADR 0009 needs an amendment.

What would be lost: a gadget with a harmless extra key stops loading until its author removes the key, and a gadget that asks for more database than a later, lower cap allows stops loading instead of running with less. Both are author errors with a clear message.

To assess: does any bundled gadget or fixture carry a key that only warns today? Is there a planned use of manifest keys the host ignores on purpose (tooling metadata)?

## Also found by Opus

Found independently in the simplification review of 2026-11-29; I agree with Fable's proposal (refuse everywhere, refuse a `max-size` past the cap). Two things to add:

- The warning depends on two hand-kept lists, `ROOT_KEYS` and `GADGET_KEYS` (`gadgets/gadget-manifest/src/lib.rs`, around lines 574-596), that must follow the field names of `Manifest` and `GadgetMeta` by hand. A field added without its list entry warns about a key the host does read. `deny_unknown_fields` removes the lists along with the warning.
- `docs/api/gadget-development.md` (around lines 2508-2511) explains the three policies to authors ("does not stop the gadget from loading ... Keys inside the other tables are not checked this way; `[permissions]` and `[settings-page]` refuse an unknown key"). With one rule it becomes one sentence. A table from the 0.11 model such as `[frontend]` (ADR 0035, build gadget UI from layout primitives) is then refused too, which the hard cut of ADR 0026 (every minor of the gadget API before 1.0 is a hard cut) allows; check the bundled manifests and the fixtures under `crates/torchsnap-gadget-runtime/tests/fixtures/` and `gadgets/released-api/manifests/fixtures/` (one of them, `minimal-gadget.toml`, mentions Tauri) before switching.
