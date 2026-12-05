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
decodes a tree strictly and walks it once; every broken rule refuses the
tree with the node's path and the reason, nothing is repaired. It refuses
a tree too deep or with more nodes, children, items, sections or images
than the caps allow, a key that is unusable or taken by an earlier
sibling, a text with control characters or past a line's or a block's
length, a value outside its bounds (each primitive's `check`), a tab group
or an actionable inside one of its own kind, a tab group without an
actionable, a spin around anything but an icon, and a second overlay or
`div` scrolled from the search field.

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
