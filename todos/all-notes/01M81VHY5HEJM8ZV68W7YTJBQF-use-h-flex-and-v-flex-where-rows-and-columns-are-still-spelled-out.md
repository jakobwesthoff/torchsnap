---
title: "Use h_flex and v_flex where rows and columns are still spelled out"
kind: refactor
component: ui
impact: low
origin: discussion
tags: [gpui-rewrite]
---
# Use h_flex and v_flex where rows and columns are still spelled out

Found on 2026-11-22 while comparing the rewrite with GPUI's own practice
in a GPUI learning session; rewritten on 2026-11-29. Zed names a row and
a column once, and its UI code reads as what an element is rather than how
it is laid out. `h_flex()` (`div().flex()`) and `v_flex()`
(`div().flex().flex_col()`) now exist in `crates/torchsnap-ui/src/flex.rs`,
exported for the windows and components, and about 60 sites use them
(`61f589a6a`). What is left is converting the sites that still spell the
layout out.

## What is left

Counted with `rg` on `gpui-rewrite`, 2026-12-05 (the count of 2026-12-01 was 45, 43 call sites and 36 in 22 files; it dropped slightly):

- `.flex_col()` appears 42 times in 33 `.rs` files of `crates/`. Two of them are in
  `flex.rs` itself, so 40 call sites remain to convert to `v_flex()`.
- `.flex()` directly followed by `.items_center()` (with or without
  `.flex_row()`, counted with `rg -U`) appears 36 times in 23 files. These
  become `h_flex().items_center()`: unlike Zed, `h_flex()` here does not
  include `items_center`.

## Decisions

- Keep the set small: only the two bundles, no further ones unless a
  layout repeats across components.
- Convert in one sweep or in each file that is touched anyway; either keeps
  the screen unchanged, which the visual tests check.
- Zed's `ui` crate is GPL-3.0-or-later: the pattern is taken, the code is
  written anew (`flex.rs`).

## Suggested change

Replace the remaining chains by `v_flex()` and `h_flex()`, keep the visual
tests green without new reference pictures.
