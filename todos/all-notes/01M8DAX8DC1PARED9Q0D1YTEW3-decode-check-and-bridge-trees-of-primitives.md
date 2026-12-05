---
title: "Decode, check and bridge trees of primitives"
kind: feature
component: gadget-host
origin: discussion
tags: [gpui-rewrite]
---
# Decode, check and bridge trees of primitives

Step 1.4 of `docs/spec/gadget-ui-plan.md`. Landed on 2026-11-27:
`check_primitives` in `gadgets/gadget-ui-host/src/primitive_check.rs`
decodes a tree strictly and walks it once. The caps refuse a tree too deep
or with too many nodes; an actionable, list, grid or tab group without a
usable key refuses it; keys and texts are cleaned and cut, children and
items past the caps are cut, and each primitive's `check` repairs its
values, each repair a diagnostic at the node's path. A tab group inside a
tab group is refused, one without an actionable draws as its child, a spin
around anything but an icon draws its child still, and a view keeps one
overlay and one `div` scrolled from the search field. A key used by an
earlier sibling drops its node, and an image past the 256th keeps an empty
box.

## What remains

- The bridge in the launcher: a checked tree goes to the GPUI backend
  through `Node::build`, with a `PrimitiveHost` of the launcher (commands
  to the gadget session, entry states, images, the clock). The renderer
  draws the markdown links past `Caps::markdown_links` as text.
- One rendered tree per primitive through the bridge.

## Done when

- The items above are built and tested.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
