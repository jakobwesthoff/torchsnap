---
title: "Let a completed request in the console name the operation that started it"
kind: improvement
component: gadget-host
horizon: someday
origin: discussion
tags: [logging, gpui-rewrite]
---
# Let a completed request in the console name the operation that started it

The developer console's `gadget.update` and `gadget.ui.update` records list the events a gadget took, among them `completed #12` when a request the gadget started has finished. `#12` is the gadget's own request number (`RequestTable::start` in `crates/torchsnap-gadget-runtime/src/runtime/requests.rs` returns it), not a console operation number (`Collector::next_op_id`, `crates/torchsnap-console/src/log.rs`). Since 2026-12-01 the record of the guest call that started a request names it as `requests=#12` (`GadgetState::start_request` notes the id, `GuestCall::drop` in `runtime/instance.rs` writes the field), so a search for `#12` finds both the start and the completion. What remains is the direct pointer from the completion to the start's operation.

## To build

`Entry` in `requests.rs` gets an `Option<OpId>` (the store's `current_op` at the start), `RequestTable::start` takes it (about 30 test call sites in `requests_tests.rs` and the host callers), and `deliver` returns it, so `update` and `ui_update` can write `completed #12 (started in op 41)`. With the console off at the start there is no number, and the text leaves it out.

A general thread mechanism for the console is being discussed (todo "Find the console records that belong together but cannot be found from one another", asqr round 143); if it lands with a parent field on operations, this becomes one use of it.

## Decisions

- 2026-12-01, Jakob, asqr round 140: not now, a todo for later; round 141: the start names the request number now (built), the completion's pointer to the start's operation stays here.

## Revisit when

A gadget author needs to jump from a completion to its start, or the thread mechanism gets a parent field.
