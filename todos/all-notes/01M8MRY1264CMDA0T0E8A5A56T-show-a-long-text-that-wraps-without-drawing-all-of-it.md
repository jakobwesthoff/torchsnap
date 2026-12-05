---
title: "Show a long text that wraps without drawing all of it"
kind: feature
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite]
---
# Show a long text that wraps without drawing all of it

A long text that wraps cannot be drawn a line at a time today, so a gadget that wants a wrapped text of any length has no component. The product owner decided in asqr round 90 (2026-11-29) to wait for a gadget that needs it before changing layout and scrolling.

## What exists

- `ui::long_text` (`gadgets/ui-kit/src/components/long_text.rs`) and unwrapped `ui::code` draw each line as a row of a `virtual_list` with `scroll_x`. Only the lines in view are drawn, and a gadget can hand over a `RowSource` of lines, so the text has no bound but the excerpt the SDK sends.
- Wrapped `ui::code` (`gadgets/ui-kit/src/components/code.rs`) is one `text` in a `div` as tall as its lines. It is not virtual, so every line is laid out in each frame, and its text is a `Block` of at most 128 000 characters. The spec ("Code", `docs/spec/gadget-ui.md`) measured 6.4 ms a frame for 5 000 lines in a 600 by 400 point pane as one `text`, against 0.3 ms for the virtualized code view.

## Why wrapping cannot be virtual

- A `virtual_list` has rows of one height, from 16 to 400 points, and the host places every row by arithmetic from that height and the order of rows and section headers, without measuring (spec, "Virtual collections"). A line that wraps has a height that depends on the width it wraps at, so the rows of a wrapped text have different heights.
- A gadget builds its tree without knowing the width of the area, so it cannot cut the text into lines that fit.

## What it would take

A list whose rows the host measures, with unequal heights. That is a change to layout and scrolling: the host would no longer place a row by arithmetic.
