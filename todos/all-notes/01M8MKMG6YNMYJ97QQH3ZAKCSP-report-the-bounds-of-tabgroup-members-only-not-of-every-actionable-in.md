---
title: "Report the bounds of tabgroup members only, not of every actionable in every frame"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, performance]
---
# Report the bounds of tabgroup members only, not of every actionable in every frame

Every actionable drawn under a frame report registers a prepaint hook
and writes its bounds into the report's map, in every frame. Only the
neighbour search and the arrow rule of a tabgroup read bounds, and only
for groups of two or more members. The rows and cells of lists and
grids, which are actionables, and lone buttons report bounds nobody
reads.

## Finding

- `crates/torchsnap-ui/src/primitive/actionable.rs` lines 65 to 91:
  `if report.is_some() || reveal.is_some()` adds `on_children_prepainted`
  and calls `report.laid_out(path, bounds)`.
- The readers: `FrameReport::bounds_of` from `primitive/keyboard.rs`
  lines 407 (`takes`, through `group_arrows`) and 428 (`move_in`,
  through `neighbour`), both for `TabStop::Group` members.
  `FrameReport::bounds` (report.rs) has no product caller.
  `group_arrows` returns no arrows for fewer than two members
  (`primitive/stops.rs` line 321) and `neighbour` finds none, so a lone
  actionable's bounds are not needed either.
- A list or grid draws its rows in view plus 200 points of overscan on
  each side (`collection.rs` line 34), each with an actionable at its
  root: for the clipboard history about 15 to 20 entries a frame, each a
  boxed closure and a map insert, at the display's rate while anything
  animates.

## Why it is worth less than it costs

Small per frame, but it is work that serves nothing, and it makes
`FrameReport` look like it needs every actionable's place.

## Proposal

Report bounds only when `context.in_tabgroup` (the actionable is a
member of a tabgroup); keep the hook for the reveal as it is. Remove
`FrameReport::bounds` or keep it for tests only.

What is lost: nothing in product code. A test that reads a row's bounds
from the report would read the layout another way.

## Effort and risk

Small. Check `primitive/tests.rs` and `keyboard_tests.rs` for reads of
row or lone-actionable bounds.

## To assess

- Will a planned feature (the select component's anchored overlay,
  spec "Planned after the conversion") need an actionable's bounds from
  the report? Then report only for actionables that anchor one.

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- `FrameReport::bounds` is read by tests (`primitive/tests.rs` around 1169, 1211, 1216, 1656); those read the layout another way or keep a test-only accessor.
