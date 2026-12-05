---
title: "Remove the duplications in the gadget platform crates"
kind: refactor
component: gadget-sdk
origin: review
tags: [gpui-rewrite]
---
# Remove the duplications in the gadget platform crates

The code size review of 2026-11-24 found that the gadget platform crates
(gadget-ui, gadget-sdk, gadget-manifest, gadget-sql; about 19 560
production lines) carry several things written more than once. Three of
the six items it listed remain. Each removes a duplicate or a
hand-written copy that drifts; lines saved are a result, not the aim.
The effect table, the macro for the WIT error mirrors and the SDK test
fakes are done.

Items 3, 4 and 6 are done by the strict JSON wire todo, which declares
each node kind once and derives the vocabulary, the builders and the
validator's output from it: doing them first would be done twice.

## Items

3. **Builders that wrap their node structs** instead of copying their
   fields (14 pairs in gadget-ui's `build.rs` and `panes.rs`; each
   builder repeats its node struct's fields and ends in a field-by-field
   `From`, for example `Text` in `build.rs` against `TextNode` in
   `node.rs`). About 250 lines. The builder API stays; the `build` tests
   in gadget-ui hold it. Goes with the wire todo.
4. **Resolve icons and highlight units in the validator** instead of
   `map_icons` and `map_highlights` (about 290 lines across the node,
   inline, item, results and view types in gadget-ui's `valid.rs` and
   `valid_view.rs`). The app side is done: a data URL over the size limit
   is dropped by core's icon gate (`resolve_entry_icon`), there is one
   `EntryIcon` type, and core's gate converts the highlights of view and
   inline trees from UTF-16 offsets to char indices
   (`char_index_highlights` in `ui_tree.rs`), so the app converts nothing
   for trees. What is left is the two maps themselves. A resolver trait on
   the validators would replace them, but the validator (`validate.rs`)
   builds `ValidNode<Icon>` in 27 places, and the old validate functions
   would stay for callers outside core (the SDK test harness in
   `gadgets/gadget-sdk/src/testing/`, the builtin clipboard gadget's view
   tests, the manifest permissions). That nets about 130 lines for a large
   change of the validator, which the strict JSON wire todo rewrites
   anyway, so the maps go with it.
6. **One vocabulary source:** `vocabulary.rs` and `vocabulary.json` hold
   the same table, kept equal by a test (`vocabulary_tests.rs`). About
   200 lines of Rust. Keep one source and generate the other (JSON loaded
   with `include_str!`, or Rust as source with the JSON written by the
   existing test). Goes with the wire todo.

Full report: the gadget platform size review attached to the plan todo
(`size-review-gadgetplatform-2026-11-24.md`).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
