# 62. Send every list and grid as an excerpt that always names its total and build only the rows sent

Date: 2026-12-03

## Status

Accepted

Amends [48. Draw large collections, grids, details and images in launcher views](0048-draw-large-collections-grids-details-and-images-in-launcher-views.md)

## Context

ADR 48 sent a list or grid of at most 300 items under 1 000 nodes whole, with no `total`, and cut a longer one to the excerpt the host asked for. A collection nobody had asked about sent its first 50 items. The SDK cut a source of at most 300 rows after building all of them, and an excerpt after building the `count` rows asked for, which is up to 512, though the 1 000-node budget kept fewer. It also merged the sections past `MAX_SECTIONS` (4 096) into the last one, so the host's refusal of more sections never fired.

A whole collection is an excerpt from 0 that holds everything, so the two modes cost a second threshold, an `Option` on the wire that each reader turned back into a number, and a 400-row list of small rows that was cut to 50. The cost of the first excerpt was measured on 2026-12-02 on an Intel i3-9100 (release, host target, median of 41 runs): a first excerpt by the node budget takes 1 to 7 ms for the gadget and the host check together, under a frame, and the 1 000-node cap, not the 512-item cap, limits it to about 142 list rows of 7 nodes or 333 emoji cells of 3 nodes. A fixed 200 saves nothing for lists. Asking for 512 and keeping 142 spent about 2.5 ms on rows that were never sent.

## Decision

- Every list and grid goes as an excerpt. `total` is a required `u32` of the tree, `offset` stays, and `MAX_WHOLE_ITEMS`, `MAX_WHOLE_NODES` and the whole mode go. A collection short enough is the excerpt from offset 0 that holds all its items.
- A collection the host has not asked about gets the excerpt from its top with as many items as the node budget holds, up to `MAX_EXCERPT_ITEMS` (512). `DEFAULT_COUNT` (50) goes. After the first frame the launcher asks a page above and below the visible items, as before.
- The cut builds only the rows an excerpt sends. It builds one row, then as many as the rest of the budget holds at the nodes of the rows so far, and again until a row does not fit or the ask's `count` is reached. A source is therefore called for the rows sent and at most one more, the first that did not fit, in a few calls. An excerpt that would run past the end grows backwards from the last row the same way. `RowSource::into_window` and `RowWindow` give the cut this stepwise building; the gadget-facing `RowSource::new(total, build)` is unchanged.
- The cut leaves a list's sections alone and `merge_sections` goes. The host refuses a list with more than 4 096 sections as `ListTooLong` at the list's path, as it refuses any other bound.

## Consequences

- The tree schema of gadget API 0.12 changes: `total` is required on `virtual_list` and `virtual_grid`. The WIT does not carry it. ADR 26 allows this before 1.0, and 0.12 is unreleased, so the released-API copy needs nothing.
- The first tree of a collection of 51 or more items is larger than before, bounded by 1 000 nodes of rows, the tree's node cap and its text cap.
- A gadget's `RowSource` builder is called with ranges of any length down to one row, and for no row past the one that overflows the budget.
- A native or hand-built tree states its `total`. The kit's `list`, `grid`, `code` and `long_text` constructors set it to the rows given.
