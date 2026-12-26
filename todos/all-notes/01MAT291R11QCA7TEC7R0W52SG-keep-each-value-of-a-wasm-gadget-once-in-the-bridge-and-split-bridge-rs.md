---
title: "Keep each value of a WASM gadget once in the bridge and split `bridge.rs`"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification]
---
# Keep each value of a WASM gadget once in the bridge and split `bridge.rs`

`WasmGadgetBridge` and the `InstanceSlot` it owns both hold the same facts about one gadget, and their file has 1828 lines. One reviewer in the cleanup review of 2026-12-26 found this. It was read in the code and not tried.

## Today

In `crates/torchsnap-gadget-runtime/src/bridge.rs`, both structs hold:

- the gadget's id and its console
- its source, as `gadget_source` in one and `view_files` in the other
- the probe that tests use to stop a start at a given point; `with_start_probe` has to set both
- an `AppIconResolver`, built twice from the same cache
- the gadget's name, once through the manifest and once as `gadget_name`

The block around `MigrationWatch` (about 135 lines) reports slow migrations and needs nothing of the bridge.

## Proposal

Each value lives in the slot, and the bridge reads it there. Then split the file:

- `bridge/mod.rs`: the bridge, its construction and its implementation of `Gadget`
- `bridge/instance_slot.rs`: the slot and its rules
- `bridge/start.rs`: from `enable` to the open lane, with the undo of a cut start
- `bridge/teardown.rs`: disable and shutdown
- `bridge/migration_watch.rs`

Do the fields first and the moves in a second commit, so that the moves show as moves.

## Watch out for

The slot is shared with the lane and with hooks that outlive a call. Nothing that is moved into it may hold the bridge itself, or gadget and bridge keep each other alive.

`bridge_tests.rs` and `hostile_tests.rs` hold the behaviour. Some of these tests set fields of the slot directly, so the names of `crashed`, `abort_requested` and `fail_start` should stay in this step.

Done when no value is in both structs and the setters for tests write one field.

Against it: `bridge_tests.rs` (about 8000 lines) stays one file or needs a split of its own.

Effort: medium.

## Relations

- Relates to: [Fix the always-empty migrations list in the bridge's SqlConfig](01KWFZ4KKAQ7SPWNM2NCKET1GJ-fix-the-always-empty-migrations-list-in-the-bridges-sqlconfig.md), which removes another field and a parameter of `new`
