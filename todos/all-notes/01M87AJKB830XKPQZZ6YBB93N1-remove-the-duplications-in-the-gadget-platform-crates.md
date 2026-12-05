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
production lines) are mostly the job they do, but carry several things
written more than once. Each item below removes a duplicate or a
hand-written copy that drifts; lines saved (about 1 500 in all, an
estimate) are a result, not the aim.

## Items

1. **One effect table.** The matrix of which effects a call may carry
   exists four times: `gadgets/gadget-sdk/src/runtime/mod.rs` (around
   line 84), `gadgets/gadget-sdk/src/testing/session.rs` (around 77),
   `crates/torchsnap-core/src/wasm/judge.rs` (around 78) and
   `crates/torchsnap-core/src/views/mod.rs` (around 416). Keep one table
   beside `Effect` and derive the others from it. About 100 lines, and
   no more drift.
2. **A macro for the WIT error mirrors** in the SDK (483 lines of
   `From` and 176 of `Display`). About 300 lines. First check whether
   wit-bindgen can derive `Display` and `Error` itself.
3. **Builders that wrap their node structs** instead of copying their
   fields (14 pairs in gadget-ui's `build.rs` and `panes.rs`). About
   250 lines.
4. **Resolve icons and highlight units in the validator** instead of
   `map_icons` and `map_highlights` (281 lines). About 250 lines;
   touches core and app.
5. **SDK test fakes:** they repeat `vars.rs` (around line 65) and the
   `globset` logic, and the two drivers `testing/driver.rs` and
   `testing/session.rs` have the same method set. About 200 lines.
6. **One vocabulary source:** `vocabulary.rs` and `vocabulary.json`
   hold the same table, kept equal by a test. About 200 lines.

Items 1, 2, 5 and 6 are independent and small to medium; item 4 crosses
into core and app. Mechanical where the behaviour stays the same:
`cargo check` per commit, the touched crates' tests per item, full
gates before the merge; new code (the table, the macro) gets tests.

Full report: the gadget platform size review attached to the plan todo
(`size-review-gadgetplatform-2026-11-24.md`).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
