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
`text_size(px(N))` in the app windows and the ui crate. The constants half
is done: `6142bf190` moved the host's raw text sizes (`ROW_TEXT_SIZE`,
`ADDRESS_TEXT_SIZE` and the like) onto the type scale, and `1a61aa5f7`
makes the rule refuse constants named `*RADIUS`, `*HEIGHT` or `*SIZE` that
hold a number, with planted tests (`sizes.rs`, module `planted`, around line 487). A size
that arrives through a parameter or a variable still passes unseen:

- `identity_block` in `crates/torchsnap-app/src/windows/settings/install/modal.rs`
  (around lines 228-229): `text_size(size)` and `line_height(size + px(4.))`,
  where `size` comes from `metrics.text(step).size`.
- `crates/torchsnap-ui/src/icon.rs` (around line 115, `emoji_font_size`) and
  `crates/torchsnap-ui/src/primitive/icon.rs` (around line 81):
  `text_size(px(emoji_font))` and `text_size(px(style::emoji_size(..)))`.

Check each again before work.

## Goal

Extend the rule so that a text size from a parameter or a variable is
caught as well, with a planted test for the parameter form (none exists
yet), and decide for each site above whether it moves onto a step of the
type scale (`Label`, the kit's `TextSize`) or stays as a named exception.

Jakob agreed to the todo on 2026-11-25 (asqr 01M88ZFENNXC4FTJ1MHG5MH9XY).
