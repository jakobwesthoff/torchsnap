---
title: "Name the listed built-in gadgets once, hold the gadget sources without a lock and shorten the loader's registration blocks"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification]
---
# Name the listed built-in gadgets once, hold the gadget sources without a lock and shorten the loader's registration blocks

From the cleanup review of 2026-12-26. Two reviewers found parts of it independently, with a small and a large target. Read in the code at `24206be76`, not tried. What a loaded gadget is comes from four places that the app joins by id, one of them a list kept twice and one a map behind a lock that nothing writes after the start.

## What is there now

- `describe` in `crates/torchsnap-app/src/adapters/gadgets.rs` joins `host.gadget_sources()`, the manifests read from the `GadgetSourceRegistry`, `host.settings_pages()` and `native_metadata()`, a fixed list of three built-in gadgets in the app. A built-in gadget that is missing from that list disappears from Settings without a word (`?` inside the `filter_map`). That is also how the two internal gadgets, commands and system commands, are hidden.
- The same list of three exists again in `crates/torchsnap-app/src/test_support/repository_gadgets.rs` (`described_gadgets`).
- `GadgetSourceRegistry` (`crates/torchsnap-gadget-services/src/gadget_source/source_registry.rs`) is an `Arc<RwLock<HashMap<GadgetId, Arc<dyn GadgetSource>>>>`. It is written in one place, at the end of loading one WASM gadget in `crates/torchsnap-gadget-host/src/gadget_loader.rs`, and never after the start. Its three readers in the app (`CoreGadgets::list`, `registry_icon`, `gadget_asset_bytes` in `adapters/launcher.rs`) each take the lock and handle poisoning with a comment.
- `register_builtin_gadgets` in `gadget_loader.rs` has five blocks of the same shape. Each spells `torchsnap_builtin_gadgets::<module>::...` four to six times and `torchsnap_gadget_services::gadget_source::source::GadgetSourceKind::Builtin` once, pushes `(id, name, outcome)` into a vector, and a second loop reports the failures. For two gadgets the name is a hand-typed id string.
- `app_launcher.rs` and `system_preferences.rs` in `crates/torchsnap-builtin-gadgets/src/` write their id as a literal in the `ID` static and again in `metadata()`.

## Target, the small shape

- `pub fn listed_metadata() -> [GadgetMetadata; 3]` in `torchsnap-builtin-gadgets`, used by the adapter and the test support. A test there checks that every built-in gadget is either in the list or one of the two internal ones, so a new gadget cannot vanish silently.
- The loader fills a plain `HashMap` and the app wraps the finished map in an `Arc`. The lock, the three poison comments and `new_registry` go.
- Import the types at the top of `gadget_loader.rs` and report a failed registration where it happens, with a small local function or closure. No generic helper is needed for five calls.
- One `const` per module for the id text.

About 60 to 80 lines go.

## The large shape, not recommended now

One reviewer proposed that `register_with_caps` takes a `GadgetInfo { id, name, description, icon, version, source_kind, listed, source }`, the slot keeps it, and the host offers `gadgets()` and `source(id)`, so the app joins nothing. It removes more (about 80 to 120 lines) and makes "listed" an explicit flag, but the host then carries display data it does not use, and Jakob's goal to turn the native gadgets into WASM gadgets shrinks `native_metadata` and the five blocks by itself. If the split of `GadgetHost` gives gadgets a description record anyway, do it there.

## Against it

Five blocks are readable and built-in gadgets are added rarely. The list kept twice and the lock without a writer are the parts worth fixing even if the blocks stay.

## Tests that hold it

`gadgets_tests.rs` and `launcher_tests.rs` in the app's adapters, `gadget_loader_tests.rs` for the failure path.

Effort: small.

## Relations

- Relates to: [Split the gadget host's lib.rs into one file per responsibility](01KR3AKQVMTXDN037M7XJKQ820-split-the-gadget-hosts-lib-rs-into-one-file-per-responsibility.md), the place for the large shape
- Relates to: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md), which removes built-in gadgets from these lists
