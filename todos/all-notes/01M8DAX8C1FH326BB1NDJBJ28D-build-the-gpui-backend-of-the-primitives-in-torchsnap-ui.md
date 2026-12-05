---
title: "Build the GPUI backend of the primitives in torchsnap-ui"
kind: feature
component: ui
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
`image`, `markdown`, the actionable's click, and GPUI tests of the layout
defaults, the token mapping and the selected look.

## What remains

- `animate`: `pulse`, `slide`, `spin` (only around an `icon`), still under
  Reduce Motion. Today the child draws as it is.
- `virtual_list` and `virtual_grid` as `RenderOnce` elements that draw only
  the rows in view, fit the grid's columns to the width and draw the
  placeholder for rows not sent. Today the sent rows stack.
- The scrollbar of a scrolling `div` (`ScrollView`'s).
- The overlay's frame placement; focus and Escape belong to step 1.6.
- A relative `time` that redraws as it ages, as `TimeLabel` does.
- Screenshot tests of a tree of every primitive, light and dark, on macOS
  and Linux.

## Done when

- The items above are built, and the screenshot tests pass on Linux.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
