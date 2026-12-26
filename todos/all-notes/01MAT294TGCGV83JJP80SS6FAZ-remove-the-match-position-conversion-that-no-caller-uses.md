---
title: "Remove the match position conversion that no caller uses"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification]
---
# Remove the match position conversion that no caller uses

From the cleanup review of 2026-12-26. One reviewer found the UTF-16 highlight path; checking it showed that the conversion in `torchsnap-base` is already dead. Read in the code, not tried.

`crates/torchsnap-base/src/unicode.rs` holds `GraphemePositions`, `GraphemePositions::empty`, `GraphemePositions::into_utf16`, `Utf16Positions::from_graphemes` and `Utf16Positions::from_substring`. No code outside `unicode_tests.rs` calls any of them: matching moved to `gadgets/gadget-ui` (`Matcher::highlights`, `highlight.rs`), which returns UTF-16 offsets itself. Production code only wraps a finished list (`Utf16Positions(..)` in `torchsnap-gadget-host/src/lib.rs` and `torchsnap-gadget-runtime/src/ui_tree.rs`) or calls `Utf16Positions::empty()`. The items are `pub` in a library crate, so the compiler does not warn. The comments still explain them with JavaScript string indexing and the Tauri launcher, and one says `gadget_host` and `entry_store` use `from_graphemes`, which they do not.

## Proposal

- Delete `GraphemePositions`, the two constructors and the conversion, with their tests in `unicode_tests.rs`.
- Drop `unicode-segmentation` from `crates/torchsnap-base/Cargo.toml` (this module is its only user in the crate).
- Keep `Utf16Positions` as the newtype, or replace it with `Vec<u32>` and name the unit on the two fields of `ScoredEntry` (the app's ports and rows already pass `Vec<u32>`). With the newtype kept, rewrite its comment without JavaScript; with `Vec<u32>`, delete the module and its mention in the crate's `README.md` and `Cargo.toml` description.

About 120 lines of code and 135 of tests go. Grapheme and surrogate handling stays covered by the tests of `gadget-ui`'s matcher and highlight module; check before deleting that each case of `unicode_tests.rs` (flags, combining marks, an index past the end) has a counterpart there.

Against it: none found beyond the churn.

## Done when

`rg GraphemePositions crates` finds nothing and the gates pass.

Effort: small.

## Relations

- Relates to: [Remove the code that only `#[allow(dead_code)]` keeps alive](01M8MJT4T2TVB1QS3KVK4AC97Q-remove-the-code-that-only-allow-dead-code-keeps-alive.md), which lists two of these items
