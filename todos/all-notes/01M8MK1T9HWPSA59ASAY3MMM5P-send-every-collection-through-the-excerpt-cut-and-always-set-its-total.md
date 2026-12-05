---
title: "Send every collection through the excerpt cut and always set its total"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Send every collection through the excerpt cut and always set its total

A list or grid crosses the wire in one of two modes. "Whole" (at most
300 items under 1 000 nodes) sends every item with `total: None`;
"excerpt" sends up to 512 items under a 1 000 node budget with
`total: Some(n)` and an `offset`. A whole collection is an excerpt that
starts at 0 and holds everything, so the split costs a second threshold,
an `Option` on the wire that every reader turns back into a number, and
a flag, while a 400-item list of one-node rows, which fits every budget,
is cut to 50 items and has to be asked for again.

## Finding

- `gadgets/gadget-ui/src/excerpt.rs` lines 24 to 30: `MAX_WHOLE_ITEMS = 300`
  and `MAX_WHOLE_NODES = 1_000` beside `MAX_EXCERPT_ITEMS` (512, the host's
  collection cap) and `MAX_EXCERPT_NODES = 1_000`.
- Same file, `Walk::collection` lines 307 to 353: builds a short source
  whole to count its nodes, picks the mode, and writes `*items.total =
  None` or `Some(total)`; `CutCollection::excerpted` records which.
- The wire field `total: Option<u32>`, `gadgets/ui-kit/src/primitives.rs`
  lines 539 and 649. Every reader maps `None` to the length:
  `crates/torchsnap-ui/src/primitive/virtual_list.rs` line 29 and
  `virtual_grid.rs` line 31 (`props.total.unwrap_or(props.rows.len())`),
  `primitives.rs` lines 579 and 678 (`map_or(self.rows.len() ...)`),
  `check_excerpt` lines 735 to 765, `torchsnap-ui/src/primitive/keyboard.rs`
  lines 689 to 700 ("A list or grid sent whole has no `total`"), and the
  kit's stop walk carries the `Option` along
  (`gadgets/ui-kit/src/stops.rs` line 115).
- The spec states both modes ("A list or grid of at most 300 items whose
  items hold fewer than 1 000 nodes goes whole. A longer one is cut ...";
  "a source of at most 300 items it builds whole").

## Why it is worth less than it costs

The case served is "a short list arrives complete without a round
trip". The excerpt path already serves it when the host's ask covers the
list: an excerpt of a short list is the whole list at offset 0. What the
whole mode adds is the default for a collection the host has not asked
about: all of it instead of `DEFAULT_COUNT` (50). That can be the
excerpt's own default (the most `MAX_EXCERPT_ITEMS` the node budget takes,
or all items up to that cap), which then holds for 301 to 512 items too.
The `Option` buys a few bytes on the wire for short lists and costs a
`map_or` at seven readers and a "whole or not" question in the spec.

## Proposal

- One mode: every collection goes through `excerpt`; a collection the
  host has not asked about starts at 0 with the most items the budget
  takes (up to `MAX_EXCERPT_ITEMS`), not 50.
- `total: u32` (always set, default when building a tree by hand: the
  number of rows given, which the SDK's cut fills in) and `offset: u32`.
  Drop `MAX_WHOLE_ITEMS`, `MAX_WHOLE_NODES`, `CutCollection::excerpted`, the
  `unwrap_or`/`map_or` readers and the spec's whole-mode sentences.
- Alternative: keep the modes but drop the `Option`, writing
  `total = len` for a whole collection. Removes the readers' mapping,
  keeps the thresholds.

What is lost: a 300-item list no longer ships whole when its nodes go
over the per-excerpt budget but under the tree cap (today whole wants
under 1 000 nodes, the same number, so nothing changes there). The first
tree of a list of 51 to 512 items gets larger than today (up to the
budget instead of 50 items); the node and text caps still bound it.

## Effort and risk

Small to medium. A wire change of gadget API 0.12 (ADR 26 (evolve the gadget interfaces additively: a new minor before 1.0 is a hard cut): before 1.0
no compatibility). Tests in `excerpt_tests.rs` that pin the whole mode
(six name `WHOLE_*` or `total: None`), the kit's `wire_tests.rs`, the
screenshot trees that build lists by hand. The docs: spec "Virtual
collections", `docs/api/gadget-development.md` if it names the modes.

## To assess

- Is the first excerpt of an un-asked collection better at 50 items
  (smaller first tree, faster first frame) or at the budget (fewer
  asks)? The answer decides whether one mode is possible without a
  larger first tree.
- Should a hand-built tree (native gadget, tests) still be allowed to
  leave `total` out, defaulting to the rows given?

Found by Opus in the review of 2026-11-29 (rendering).

## Also found by Fable

I agree with one mode. One more piece of the cut that handles a case instead of reporting it: `merge_sections` (`gadgets/gadget-ui/src/excerpt.rs:165-169`, called at 329) truncates a collection's sections to `MAX_SECTIONS` (4 096) without a word, so the items of every later section join the last one kept and lose their headers. The host then "refuses a collection with more" (`Caps::sections`), a refusal the SDK's truncation makes unreachable for any gadget that goes through the cut. A list with more than 4 096 section headers is a bug in the gadget; the cut could leave the sections alone and let the host refuse the tree with the path, or log it as it logs a tree over the node cap. That removes the function, its test, and the sentence in `report.rs` that explains the merge.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium. Wire change of 0.12.
- Both reviewers agree on one mode. Take Fable's addition too: `merge_sections` silently truncates past 4 096 sections, which makes the host's refusal unreachable; leave sections alone and let the host refuse.
- On the open question I would start an un-asked collection at the node budget, not at 50: the node and text caps bound the first tree either way. The grid section fields are already gone.
