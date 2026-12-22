---
title: "The launcher drops a gadget's own order of equal-score rows behind a search prefix"
kind: bug
component: ui
impact: low
origin: review
tags: [ux]
---
# The launcher drops a gadget's own order of equal-score rows behind a search prefix

Found on 2026-12-15 while checking a draft of the host internals doc against
the code. Behind a search prefix the host keeps the gadget's order for rows of
equal score, but the launcher sorts every batch again by score, gadget id and
entry id. On screen, rows of equal score behind a prefix always come in entry
id order, whatever order the gadget answered in. The same holds for a refresh
behind a prefix.

## Problem

- The host sorts a prefix batch by score alone with a stable sort, and its
  comment says this keeps the gadget's intended order
  (`crates/torchsnap-gadget-host/src/lib.rs`, `GadgetHost::search`, around
  line 2080). `refresh_run` does the same behind a prefix (around line 1690).
- The app adapter drops `matched_prefix` (`convert_message` in
  `crates/torchsnap-app/src/adapters/launcher.rs`, around line 439).
- `ResultSet::apply_batch` (`crates/torchsnap-app/src/windows/launcher/results.rs`)
  flattens every batch and sorts with `compare_entries`: score descending,
  then source, then id. `Refreshed` goes through the same `merge_batch`
  (`crates/torchsnap-app/src/windows/launcher/mod.rs`).
- An unscored row gets score 0 (`gadgets/gadget-ui-host/src/rows.rs`, around
  line 228), so a gadget that leaves its rows unscored has its whole list
  re-sorted by entry id.

Read in the code, not reproduced (2026-12-15).

Two tests pin the current behaviour, `sorts_by_score_then_source_then_id` and
`code_point_order_puts_uppercase_first` in
`crates/torchsnap-app/src/windows/launcher/results_tests.rs`: the second
feeds one source the batch `[a, B]` and expects `[B, a]`. No host test pins
that a prefix search keeps the gadget's order.

## Impact

No shipped gadget has a search prefix today: `gadgets/bundled.toml` lists only
view prefixes, and no built-in gadget has search prefixes. The template
gadget (`tpl:`) and every third-party gadget with a search prefix are
affected. `docs/Gadget-Architecture/03-search-pipeline.md` ("Prefix routing",
"Sort comparator") describes the host's intent and the launcher's re-sort
side by side.

## Fix

Decided on 2026-12-17: the launcher gives every entry its place when a
batch arrives, a running batch number and the entry's index in that
batch, and sorts by score descending, then gadget id, then batch number,
then index. The host and its types stay as they are.

- Each batch already arrives ordered by the host: by `cmp_sort_key`
  (score, gadget id, entry id) without a prefix, by score alone behind one.
  Frecency is part of the score before the host sorts. Sorting by batch
  number and index keeps that order, so a search without a prefix shows
  the same order as today, and the gadget's order behind a prefix stays.
- A refresh replaces its batch and keeps the batch's number.
- The order stays total and explicit, so
  `ListState::keep_entry_after_merge` keeps its binary search by
  `compare_entries`.
- The one change without a prefix: a catalog row and a query row of the
  same gadget with equal scores no longer tie-break by entry id. The
  catalog batch is the first message of such a search, so its rows come
  first.
- The emoji picker's order does not change: in the normal search it
  answers without a prefix, and behind `:` its view orders the items
  itself.

`compare_entries` is also used in
`crates/torchsnap-app/src/windows/launcher/screenshots/docs_gallery_tests.rs`.
The two pinning tests are rewritten to feed batches in the host's order.
`docs/Gadget-Architecture/03-search-pipeline.md`, "Sort comparator", changes
with it, or the host internals doc that replaces it.

## Done when

- A failing test first, in `results_tests.rs`: one source's batch
  `[zeta (score 0), alpha (score 0)]` shows as `[zeta, alpha]`.
- A launcher test: a `Refreshed` batch of one gadget with equal scores keeps
  its order, and a selection the user moved stays on its row.
- A host test: behind a prefix, rows of equal score leave the host in the
  gadget's order, frecency bonus included.
- A search without a prefix shows the same order as before for rows of
  different sources.
