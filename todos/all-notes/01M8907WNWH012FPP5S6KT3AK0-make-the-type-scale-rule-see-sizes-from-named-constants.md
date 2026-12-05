---
title: "Make the type-scale rule see sizes from named constants"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, testing]
---
# Make the type-scale rule see sizes from named constants

The type-scale rule in `crates/torchsnap-architecture/tests/architecture/sizes.rs`
(added with the ui middle layer, 2026-11-25) allows no raw
`text_size(px(N))` in the app windows and the ui crate. A size that comes
from a named constant passes unseen: `ROW_TEXT_SIZE`, `ADDRESS_TEXT_SIZE`
and `px(size)` in the install modal's `identity_block` (found by the
agent of that item; check each again before work).

## Goal

Move those texts onto steps of the type scale (`Label`, the kit's `TextSize`), and
extend the rule so that a text size from a constant or a parameter is
caught as well, with a planted test for each form.

Jakob agreed to the todo on 2026-11-25 (asqr 01M88ZFENNXC4FTJ1MHG5MH9XY).
