---
title: "Return keyboard focus to the console list after the operation chip clears itself"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility]
---
# Return keyboard focus to the console list after the operation chip clears itself

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding S3, range `542da996..93d8336a`). Pressing the developer console's operation chip from the keyboard removes the chip, and focus falls to the window root, where none of the list keys work.

## Problem

`crates/torchsnap-app/src/windows/console/mod.rs`: the chip's `on_click` (around lines 726-733) only calls `set_operation(None)`. The chip is a sibling of the filter, not an ancestor of anything focusable, so the keep-focus fallback (`focus_lost_restore_target`, `actions.rs` around 64-76) lands on the window root. Every list key (Up, Down, PageUp, Home, Escape-clear, S, O, C) is bound under `LIST_CONTEXT`, which only the `console-records` element carries (around 842; `keys.rs` around 67-82). The "N new" button of the same window already hands focus to the list (around 796-800). Read in the code, 2026-11-20.

The test `the_window_keys_work_after_the_focused_operation_chip_clears_itself` (`console/tests.rs` around 2410) checks cmd-f only.

## Impact

A keyboard or VoiceOver user who clears the operation filter cannot move through the records until they tab back into the list, while the hint strip still advertises the keys.

## Suggested fix

The chip's `on_click` focuses `list_focus` after clearing the operation, as the new-rows button does.

## Test

Extend the test above: after the chip press, "down" moves the selection (red today).
