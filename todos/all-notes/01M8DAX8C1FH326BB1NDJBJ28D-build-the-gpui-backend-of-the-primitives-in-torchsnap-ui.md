---
title: "Build the GPUI backend of the primitives in torchsnap-ui"
kind: feature
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Build the GPUI backend of the primitives in torchsnap-ui

Step 1.3 of `docs/spec/gadget-ui-plan.md`. The backend is
`crates/torchsnap-ui/src/primitive/`: `GpuiUi` implements the kit's `Ui`,
each node is a deferred `Built` that gets the `Scope` of the nearest
actionable, and a `PrimitiveHost` gives it commands, entry states, images
and the time. Landed on 2026-11-27: the text steps `2xs` to `3xl`
(`2ff6c4a5`), the layout, sizing and look of `div` with the state looks
(selected, focused, disabled from the host; hover and pressed through GPUI
groups), `text` with `tone_in`, line limit and highlights, `time`, `icon`,
`image`, `markdown`, the actionable's click, `animate` (`pulse`, `slide`,
and `spin` passed to the icon below, all still under Reduce Motion),
`virtual_list` and `virtual_grid` (`primitive/collection.rs`: lines placed
from the fixed heights, only those near the viewport drawn, the
placeholder for items not sent, the grid's columns fitted to the last
frame's width), a relative `time` that redraws every minute, screenshot
stories of the primitives (Linux references),
and GPUI tests of the layout
defaults, the token mapping and the selected look.

## What remains

- The macOS references of the `Primitives` stories
  (`tests/visual/stories/primitives.rs`), which only have Linux references
  so far: `just test-visual-update` on the Mac.

The scrollbar of a scrolling `div` moved to step 1.5, which keeps its
scroll handle. The overlay is a scrim with its child in the middle; its
frame is the dialog frame component of step 1.7, its focus and Escape
belong to step 1.6.

## Done when

- The items above are built, and the screenshot tests pass on macOS and
  Linux.

## Relations

- Blocked by: a session on the Mac
- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
