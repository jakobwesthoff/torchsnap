---
title: "An open Select stays open when focus leaves it"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# An open Select stays open when focus leaves it

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-5, at `542da996`). An open Select closes only on Escape, a click outside or a choice. Tab, Shift-Tab or a programmatic focus move leave the option list drawn over the page. The exact Tab path is a hypothesis read from the code: write the test first.

## Problem

`crates/torchsnap-ui/src/controls/select.rs` (around lines 352-520) has no blur or focus-out handling. `Shared::on_key_down` (around 411-444) handles up, down, home and end and returns for every other key, so Tab goes to GPUI's focus-next action while `SelectState.open` stays true. The popover (`overlay/popover.rs`, around 160-255) closes only through `on_mouse_down_out` and Escape. The list is an occluding deferred overlay. Separately, `open` survives a disable: `state.open && !disabled` (around line 499) reopens the list by itself when the control is enabled again.

## Impact

A keyboard user opens a Select with Down, presses Tab to go on: focus moves to the next control while the list still covers the controls under it and looks active.

## Suggested fix

Close on focus loss (track the trigger's focus handle with `on_blur` or `window.on_focus_out`, ignoring focus that moves into the popover) and reset `open` when the control is disabled.

## Test

GPUI test in `select.rs`: open with down, press tab, assert the popover content is gone. Second test: `disabled(true)` then `disabled(false)` leaves it closed.
