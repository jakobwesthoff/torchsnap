---
title: "Manifest parse leniency silently hides author mistakes"
kind: improvement
component: gadget-host
---
# Manifest parse leniency silently hides author mistakes

Leniency in manifest parsing makes gadget author typos fail silently or confusingly. Authors lose time debugging sections the parser silently ignored, and the eventual update checker inherits version strings it cannot validate.

## Problem
All four items rechecked on R3's branch `rw-r3async` (2026-11-20); none changed.

1. Unknown fields are accepted everywhere. This is intentional forward compatibility (test `ignore_unknown_fields_in_gadget_section` in `crates/torchsnap-core/src/wasm/manifest/mod.rs`; the `[frontend]` tables of the Tauri build are ignored the same way on purpose, `frontend_tables_parse_and_are_ignored`). It also means `prefixs = ["!"]`, `[permissions.htpp]`, or a `[permission]` (singular) table are silently dropped: the gadget loads with the feature missing and no diagnostic.
2. Icon strings without the exact `heroicons:` prefix fall through to the `Asset` path variant (the `GadgetIcon` deserializer in `crates/torchsnap-core/src/wasm/manifest/mod.rs`). A typo like `heroicon:beaker` becomes an asset path. It then surfaces later as a confusing "reading gadget file `heroicon:beaker`" load error, or as a missing icon, depending on the caller.
3. `version` is a free-form string (`GadgetMeta::version` in `crates/torchsnap-core/src/wasm/manifest/mod.rs`). The doc comment says it is intended for "future update checking", which will require an ordering. Nothing rejects `version = "latest"` today, and retrofitting semver validation later will break already-shipped manifests.
4. `storage.sql.migrations` entries are documented as "should resolve to a `.sql` text file" (`crates/torchsnap-core/src/wasm/manifest/storage.rs`), but only path safety is validated. A manifest pointing a migration at `assets/icon.svg` parses fine and fails later, when the bytes are applied as SQL.

## Impact
Gadget authors lose time debugging silently ignored manifest sections. The eventual update checker inherits version strings it cannot validate.

## Proposal
- Collect unknown keys during parse (a serde `flatten` catch-all per section, or a post-parse walk of the raw `toml::Value`) and log a warning naming them. A hard `deny_unknown_fields` would sacrifice forward compatibility; a warning does not.
- Validate icon asset paths end in a known image extension at parse time, so prefix typos are caught with a pointed error.
- Decide whether `version` must be semver, and validate it if so; before step U7 of the GPUI rewrite gives the gadget packages their 1.0.0 promise is the cheap moment, since no gadget outside the repository exists yet.
