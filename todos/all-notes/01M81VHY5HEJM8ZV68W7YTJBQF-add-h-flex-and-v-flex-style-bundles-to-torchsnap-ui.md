---
title: "Add h_flex and v_flex style bundles to torchsnap-ui"
kind: refactor
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite]
---
# Add h_flex and v_flex style bundles to torchsnap-ui

Found on 2026-11-22 while comparing the rewrite with GPUI's own practice
in a GPUI learning session. The rewrite writes its row and column
layouts out in full in every component: `.flex().flex_col()` appears 86
times in 43 files, `.flex()` followed by `.items_center()` (with or
without `.flex_row()`) 54 times in 35 files (counted with `rg -U` on
`gpui-rewrite`, 2026-11-22). Zed names these two layouts once, and its
UI code reads as what an element is rather than how it is laid out.

## What Zed does at the pin (zed `faf8f0b6`)

- `crates/ui/src/traits/styled_ext.rs`: a `StyledExt: Styled + Sized`
  trait with `h_flex` (`flex().flex_row().items_center()`) and `v_flex`
  (`flex().flex_col()`) as default methods, line 26 onwards, and a
  blanket `impl<E: Styled> StyledExt for E {}` at line 134, so every
  styled element has them.
- `crates/ui/src/components/stack.rs:7` and `:13`: free functions
  `h_flex()` and `v_flex()` returning `Div`, for chains that start with
  a fresh element.
- Zed's `ui` crate is GPL-3.0-or-later: take the pattern, write the code
  anew. It is a few lines.

## Today in the rewrite

`crates/torchsnap-ui/src/traits.rs` has traits for control states
(`Disableable`, `Selectable`, `Sizable`), exported through
`crates/torchsnap-ui/src/prelude.rs`, but no style trait. The only
layout helper found is a private `fn column() -> Div` in
`crates/torchsnap-ui/src/gallery/shared_states.rs`. Nothing behaves
wrong; this is readability and one place to change a layout.

## Suggested change

Add a `StyledExt` trait with `h_flex` and `v_flex` and a blanket impl
over `Styled`, plus the two free functions, in `torchsnap-ui`, and
export them through its prelude. Move existing chains over where a file
is touched anyway, or in one sweep; either keeps the screen unchanged,
which the visual tests check. Keep the set small: only bundles that
repeat across components.
