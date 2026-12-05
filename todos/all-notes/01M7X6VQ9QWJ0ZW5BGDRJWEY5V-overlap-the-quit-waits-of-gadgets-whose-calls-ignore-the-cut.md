---
title: "Overlap the quit waits of gadgets whose calls ignore the cut"
kind: improvement
component: gadget-host
impact: low
horizon: someday
origin: review
tags: [gpui-rewrite, concurrency, performance]
---
# Overlap the quit waits of gadgets whose calls ignore the cut

Found in the R3 diff review of 2026-11-20 (finding A5) and narrowed by `9c2b795e`. At quit, a gadget whose call ignores the cut (stuck in host code that does not read the abort flag) still holds the quit for its own abort window and the bounded release of its capabilities, about 2 s, before the next stuck gadget's wait begins. With three such gadgets, quit takes about 3 s plus 3 x 2 s instead of 3 s plus one abort window.

## Problem

`disable_slots_within` in `crates/torchsnap-core/src/gadget_host.rs` cuts every gadget that is still busy at the shared 3 s deadline: a watchdog thread calls `Gadget::abort_calls` on each such slot at once, so the abort windows of gadgets that stop on the cut overlap (`9c2b795e`, ADR 0119). The waits after the cut do not overlap: the function still calls `disable_by(deadline)` for one slot after another, and `WasmGadgetBridge::disable_by` (`crates/torchsnap-core/src/wasm/bridge.rs`) waits up to 1 s for the cut call and then up to 1 s more for the release of the capabilities. Read in the code, not reproduced (2026-11-20).

## Goal

The waits of gadgets that ignore the cut overlap as well, so quit ends within the deadline plus one abort window and one release wait, however many gadgets are stuck.

## Proposal

Run the `disable_by` of each slot on its own scoped thread in `disable_slots_within`, or split `disable_by` into a part that does not wait and one shared wait followed by the bounded `clear_caps`. A shared abort deadline inside `disable_by` was tried in the R3 fix batch and rejected: it left a second stuck gadget no abort window at all.

## Done when

A test beside `quit_cuts_every_stuck_gadget_at_the_deadline_without_waiting_for_the_others` (`gadget_host.rs`) with several fake gadgets whose `disable_by` ignores the cut shows the quit ends within the deadline plus one abort window and one release wait.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
- 2026-11-20, lead: the cut of every busy gadget at the shared deadline landed in `9c2b795e`; the remaining sequential wait for gadgets that ignore the cut is parked.

## Revisit when

A quit with more than one gadget stuck in host code is seen taking several seconds longer than the deadline plus one abort window, or a host import is found that does not end on the abort flag.
