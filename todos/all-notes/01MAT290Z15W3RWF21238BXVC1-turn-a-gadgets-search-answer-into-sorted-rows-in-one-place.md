---
title: "Turn a gadget's search answer into sorted rows in one place"
kind: refactor
component: gadget-host
origin: review
tags: [cleanup, simplification]
---
# Turn a gadget's search answer into sorted rows in one place

The host turns what a gadget answers to a search into the rows of a batch in three places, with the same steps written out each time. Two reviewers in the cleanup review of 2026-12-26 found this independently. It was read in the code and not tried.

## Today

All three are in `crates/torchsnap-gadget-host/src/lib.rs`: the prefix branch of `GadgetHost::search`, its fan-out loop over the gadgets without a prefix, and `GadgetHost::refresh_run`. Each takes the inline view out of the answer (`take_inline`), checks and names the entries (`process_gadget_response`), applies the frecency scores, sorts, keeps the entries for a later action (`store_sourced_entries`), sends a message and updates the inline view.

The sort differs on purpose. Behind a prefix, the rows are sorted by score alone and stably, so the gadget's own order holds among equals. Without a prefix, `cmp_sort_key` orders the rows of all gadgets. `refresh_run` has to repeat that choice through `prefix_mode`, and a change to one place can miss the others.

The same file also writes `slots.iter().find(...)` with "this id, and active" in `refresh_run`, `update_inline`, `view_prefix`, `sessions_of` and `open_view`.

## Proposal

One function for the steps up to the sorted and stored rows, with the order as an argument. The callers keep the sending, because their messages and conditions differ.

```rust
enum RowOrder {
    /// One gadget answers behind its prefix: score only, its own order among equals.
    OfTheGadget,
    /// Rows of several gadgets in one list.
    Merged,
}

fn ranked_rows(&self, generation: SearchGeneration, source: &GadgetId,
               response: GadgetResponse, order: RowOrder) -> Vec<ScoredEntry>

fn active_slot(&self, id: &GadgetId) -> Option<&GadgetSlot>
```

## Watch out for

- The prefix branch always sends a batch, also an empty one, and never asks `sends_a_batch`. The fan-out asks. Keep both.
- `matched_prefix` is only in the message of the prefix branch, and a refresh sends `Refreshed`.
- `find_dispatch_target` and `is_bundled` look for a slot under other conditions and stay as they are.

The search tests in `src/tests.rs` and `src/search_refresh_tests.rs` hold the order, the batches and the refresh. It is done when `cmp_sort_key` and the stable sort by score are each called in one place.

Against it: the three places are close together and each reads from top to bottom today.

Effort: small.

## Relations

- Relates to: [Keep a panicking gadget from aborting the whole search and execute pipeline](01KWG1PH0QCDQTARA5JCW7ABYK-keep-a-panicking-gadget-from-aborting-the-whole-search-and-execute.md), which changes the lines just before these steps
