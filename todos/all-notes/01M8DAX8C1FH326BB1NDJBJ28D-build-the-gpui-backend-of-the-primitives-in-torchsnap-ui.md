---
title: "Build the GPUI backend of the primitives in torchsnap-ui"
kind: feature
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Build the GPUI backend of the primitives in torchsnap-ui

Step 1.3 of `docs/spec/gadget-ui-plan.md`. One function per primitive returning a styled `div()`, `RenderOnce` elements for `VirtualList`, `VirtualGrid`, overlay and the scrolling `div`, the state variants from the nearest actionable, `animate`, and `TextStep` on the nine steps `2xs` to `3xl` with `base` at 14 px, every caller moved.

## Done when

- GPUI tests cover the layout defaults and the token mapping, and screenshot tests run on Linux.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
