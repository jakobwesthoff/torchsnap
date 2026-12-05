---
title: "Decide whether a gadget may set its list row height in points"
kind: feature
component: gadget-sdk
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Decide whether a gadget may set its list row height in points

A gadget's list has one row height for all its items, picked from three
classes: `RowSize::Single`, `Double` and `Triple` (a title with one, two
or three subtitle lines; `gadgets/gadget-ui/src/geometry.rs`, 2026-11-24:
`ROW_HEIGHT`, 76 and 96 points). Grids pick a `CellSize` class the same
way. Jakob asked on 2026-11-24 whether a gadget should be able to set a
row height of its own instead, since the windowing only needs one known
height per list and a free number would make no difference to it.

## Context

- The SDK, core and the launcher compute the window from the same known
  heights (`geometry.rs` module doc), so whatever the gadget sets must
  reach all three, through the UI tree's list props.
- A free height lets a row's content (title, subtitles, icon) overflow or
  leave empty space; the classes tie the height to what a row shows.

## Open questions

- Free points, more classes, or a height derived from a declared number
  of subtitle lines?
- Bounds (a minimum and maximum height), and how the validator reports a
  value outside them.
- The same for grid cells?

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
