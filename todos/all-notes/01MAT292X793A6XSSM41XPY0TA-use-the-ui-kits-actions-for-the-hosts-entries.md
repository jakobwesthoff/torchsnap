---
title: "Use the UI kit's `Actions` for the host's entries"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification]
---
# Use the UI kit's `Actions` for the host's entries

Two reviewers of the cleanup review of 2026-12-26 found independently that the host has a copy of the UI kit's `Action` and `Actions`. Read in the code, not tried. Changes only host code: no WIT, and nothing in the kit has to change.

## What is there now

- `gadgets/ui-kit/src/actions.rs`: `Action<C>` and `Actions<C>`, six optional slots, builders, `iter`, `try_map`.
- `crates/torchsnap-gadget-services/src/host_api/commands/types.rs`: `Action<C>` and `EntryActions<C>`, the same three fields and the same six slots. The file already imports `Slot` and `Icon` from the kit.
- `crates/torchsnap-gadget-runtime/src/ui_tree.rs`, `entry_actions`: copies one into the other slot by slot, for rows, inline views and the catalog.

ADR 0006 names the kit's `Actions` as the type of an entry's actions. The copy is the odd one out.

## Target

`CatalogEntry`, `ScoredEntry`, `InlineOffer` and the entry store hold `torchsnap_ui_kit::Actions<C>`. `Action`, `EntryActions`, `entry_actions` and most of `types_entry_actions_tests.rs` go: roughly 200 lines of code and 100 of tests.

The two differ in small ways:

| Host copy | Kit | What to do |
|---|---|---|
| `get(slot)`, one caller outside tests (`crates/torchsnap-gadget-host/src/lib.rs`) | none | find the slot in `iter()` |
| `destructive(slot)`, one caller outside tests (`system_commands/mod.rs`) | `Action::destructive()` | set `actions.primary` to `Action::labeled(..).destructive()` |
| `Action::unlabeled` | `Action::new` | rename |
| `try_map` consumes and returns the error | borrows and returns the slot with the error | adapt two callers |
| `Action::labeled` takes the label as it is | cleans it and cuts it to a line | nothing; the native labels are short constants |
| struct literals | `#[non_exhaustive]` | use the builders |

## Watch out

- About fifteen struct literals in tests of four crates become builder calls.
- `crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs` compares Debug text with `EntryActions {` in four places. The text becomes `Actions {`.
- `crates/torchsnap-app/src/ports/launcher.rs` has a third `Action`, with a slot and without a command. It is the launcher's own view of an action. Leave it.

## Done when

`rg 'EntryActions' crates` finds nothing and `just fullcycle` passes. The architecture tests already allow these crates to use the kit (ADR 0033).

## Against it

A change to the kit's type then reaches the host's rows directly. That is the wish behind ADR 0006, and today such a change has to be made twice.

Effort: medium.

## Relations

- Relates to: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md), as native rows then use the type that WASM gadgets use
