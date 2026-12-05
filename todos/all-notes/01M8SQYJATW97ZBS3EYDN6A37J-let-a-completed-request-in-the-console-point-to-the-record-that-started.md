---
title: "Let a completed request in the console point to the record that started it"
kind: improvement
component: gadget-host
horizon: someday
origin: discussion
tags: [logging, gpui-rewrite]
---
# Let a completed request in the console point to the record that started it

Since 2026-12-01 the developer console's `gadget.update` record lists the events a gadget took, among them `completed #12` when a request the gadget started has finished. The `#12` is the gadget's own request number, the value `RequestTable::start` (`crates/torchsnap-gadget-runtime/src/runtime/requests.rs`) returns to the gadget. It is not a console operation number: the console numbers its operations separately (`Collector::next_op_id`, used by `Log::op` in `crates/torchsnap-console/src/log.rs`), and no record writes the request number when the request starts (checked 2026-12-01). So today `completed #12` points to nothing a reader can find in the console.

## Ways to link them

- **The start names the request number** (probably cheap): the operation of the guest call that starts a request (the store's `current_op`, `runtime/state.rs`) gets a field such as `request=12`, so searching the console for the number finds the start. No new state in the request table. Check that the start's caller has the operation at hand.
- **The completion names the start's operation number** (dearer): `Entry` in `requests.rs` gets an `Option<OpId>`, `RequestTable::start` a parameter (about 30 test call sites in `requests_tests.rs` and the host callers), and `deliver` returns it so `update` and `ui_update` can write `completed #12 (started in op 41)`. With the console off at the start there is no number, and the text leaves it out.

## Decisions

- 2026-12-01, Jakob, asqr round 140: not now, a todo for later. His question then: "moment auf was verlinkt denn dann #12 in deinem beispiel ist das nicht der thread der operationen?" (answered: it is the gadget's request number, not the console's operation number, as above).

## Revisit when

A gadget author needs to follow a request in the console, or at the next sweep.

## Relations

- Relates to: [Show in the developer console which events a gadget took](01M8RPM9KJK89SH05V80QDZMXY-show-in-the-developer-console-which-events-a-gadget-took.md)
