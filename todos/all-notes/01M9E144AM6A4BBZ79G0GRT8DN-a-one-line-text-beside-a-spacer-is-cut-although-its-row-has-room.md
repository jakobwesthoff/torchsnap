---
title: "A one-line text beside a spacer is cut although its row has room"
kind: bug
component: ui
origin: implementation
tags: [rendering]
---
# A one-line text beside a spacer is cut although its row has room

In a gadget view, a `text` placed directly in a row next to
`ui::spacer()` gets less than its width from the host's layout and ends
in an ellipsis, though the row has plenty of free room. Seen on
2026-12-09 in the calendar gadget's banner: "Wednesday, 9 December 2026"
(`TextSize::Lg`, `Weight::Semibold`, `max_lines: Some(1)`) drawn cut in
a 680 point card, in a row of the text, a spacer and two badges.

## Problem

Seen in the docs gallery picture of the calendar; not yet reproduced in
a test. Where the width goes missing is open: how the renderer's text
element (`crates/torchsnap-ui/src/primitive/text.rs`) reports its size
to taffy, how GPUI measures and cuts a text with a line limit, or the
spacer's sizing (`ui::spacer` in `gadgets/ui-kit/src/components/frames.rs`).

## Workaround

The calendar puts the text in a column with `grow: 1` and
`min.width: 0`, as the kit's list entries hold their titles (branch
`calendar-gadget`, commit 18a26a398).
