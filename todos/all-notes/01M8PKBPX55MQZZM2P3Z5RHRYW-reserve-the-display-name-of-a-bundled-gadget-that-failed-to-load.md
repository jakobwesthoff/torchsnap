---
title: "Reserve the display name of a bundled gadget that failed to load against user gadgets"
kind: bug
component: gadget-host
origin: implementation
tags: [gpui-rewrite, security]
---
# Reserve the display name of a bundled gadget that failed to load against user gadgets

A bundled gadget's display name, such as "Calculator", is protected against a user gadget only once the bundled gadget has loaded. If the bundled gadget fails to load, a user gadget with another id can take the same name, and the user then sees two gadgets that look alike or the wrong one under the familiar name. Found on 2026-11-30 while fixing "bundled gadget ids are reserved" (`3c26282c`), which reserved the ids but not the names.

## Problem

Read in the code on 2026-11-30, not reproduced yet. `load_wasm_gadgets_listing` in `crates/torchsnap-core/src/gadget_loader.rs` starts with `protected = gadget_name::fixed_protected_names()` (the host's own names, `crates/torchsnap-host-api/src/gadget_name.rs`). A bundled gadget's name enters the list only in the `Ok` arm after `load_single_wasm_gadget`, where `protected.push(ProtectedName::new(Some(&gadget_id), &name))` runs for sources that ship with the app. The ids come from `gadgets/bundled.toml` through `bundled_gadget_ids()` and are reserved before any gadget loads. A user copy is checked with `check_display_name(display_name, id, &protected)` against that list, so a bundled gadget that failed (a broken archive, a failed capability provisioning) leaves its name out.

## Suggested fix

Read the bundled gadgets' names from the bundle before any gadget loads and reserve them in `protected` as the ids are reserved. The names are in the `manifest.toml` of each bundled archive, which the System root holds; `bundled.toml` lists ids only, so either read the manifests of the listed archives up front (a manifest that cannot be read is logged and its name stays unprotected, but its id stays reserved), or add the display names to `bundled.toml` and let a test check that they match the manifests, as the file's prefixes table is checked today.

Write the test first: a fixture where a bundled gadget does not load and a user gadget of another id carries its name must fail to load with the name refusal; run it, see it fail, then fix. Cover the id-same-name case of the bundled gadget itself and a bundled gadget that loads, which must keep working.

## Done when

- A user gadget cannot take the display name of any bundled gadget, whether that gadget loaded or not, and the refusal shows as the gadget's load failure with the name in its reason.
- `docs/Gadget-Architecture/01-overview.md` and `docs/api/gadget-development.md`, which `3c26282c` changed for the ids, say the names are reserved the same way, and the CHANGELOG has a `Fixed` entry.
