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

Items 3 and 6 are done by the strict JSON wire todo, which declares each
node kind once and derives the vocabulary and the builders from it: doing
them first would be done twice. Item 4 is done by the bridge todo.

## Items

3. **Builders that wrap their node structs** instead of copying their
   fields (14 pairs in gadget-ui's `build.rs` and `panes.rs`; each
   builder repeats its node struct's fields and ends in a field-by-field
   `From`, for example `Text` in `build.rs` against `TextNode` in
   `node.rs`). About 250 lines. The builder API stays; the `build` tests
   in gadget-ui hold it. Goes with the wire todo.
4. **Resolve icons and highlight units in the validator** instead of
   `map_icons` and `map_highlights` (about 280 lines across 9 types in
   `valid.rs` and `valid_view.rs`). Today an icon passes two maps: the
   core's `gate_icon` (`crates/torchsnap-gadget-runtime/src/ui_tree.rs`,
   wire `Icon` to the host-api `EntryIcon`) and the app's `convert_icon`
   (`crates/torchsnap-app/src/adapters/launcher.rs`, host-api
   `EntryIcon` to the port's `EntryIcon` in `ports/launcher.rs`, which
   drops a data URL over the app's size limit). The highlights are
   converted from UTF-16 to char indices once, in the app. Checked on
   2026-11-25: a `Resolve` trait on the validators (icon and highlight
   unit per host, the old validate functions kept with an identity
   resolver) removes the core's second map and `map_highlights`, but
   `map_icons` stays as long as the app has an `EntryIcon` type of its
   own, and the core would hold two highlight units (rows stay UTF-16 in
   `Utf16Positions`, view and inline trees would hold char indices). That
   adds more than it removes. It is done when the bridge round makes the
   two `EntryIcon` types one and the app takes the core's trees as they
   are; then the icon and the highlight unit can be resolved once, in the
   validator.
6. **One vocabulary source:** `vocabulary.rs` and `vocabulary.json` hold
   the same table, kept equal by a test (`vocabulary_tests.rs`). About
   200 lines of Rust. Keep one source and generate the other (JSON loaded
   with `include_str!`, or Rust as source with the JSON written by the
   existing test). Goes with the wire todo.

Full report: the gadget platform size review attached to the plan todo
(`size-review-gadgetplatform-2026-11-24.md`).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Find a lighter bridge between app and core](01M8755W3AVFXZ3AMD2YDN9K93-find-a-lighter-bridge-between-app-and-core.md)
