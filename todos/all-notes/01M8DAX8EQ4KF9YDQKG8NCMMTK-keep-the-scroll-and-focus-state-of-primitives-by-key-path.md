---
title: "Keep the scroll and focus state of primitives by key path"
kind: feature
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Keep the scroll and focus state of primitives by key path

Step 1.5 of `docs/spec/gadget-ui-plan.md`. Scroll and focus handles come from `use_keyed_state`, keyed by the view session and the node's key path (ADR 106). A scrolling
`div` draws the scrollbar of `ScrollView` over that handle; the GPUI
backend (`crates/torchsnap-ui/src/primitive/mod.rs`, a TODO in `div`)
scrolls with GPUI's own state under the div's key until then.

## Done when

- A scrolling `div` keeps its offset across a new tree with the same key and starts at 0 under a new key.
- A scrolling `div` shows its scrollbar, a bar per scrolling axis.
- `ScrollView` is a scroll component with a rule per axis, the vertical
  bar at the right and the horizontal one at the bottom.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
