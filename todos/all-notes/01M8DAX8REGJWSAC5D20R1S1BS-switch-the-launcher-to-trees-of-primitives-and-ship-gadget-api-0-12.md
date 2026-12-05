---
title: "Switch the launcher to trees of primitives and ship gadget API 0.12"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Switch the launcher to trees of primitives and ship gadget API 0.12

Phase 2 of `docs/spec/gadget-ui-plan.md`, decided on 2026-11-27: the
launcher switches at once, with no time in which trees of API 0.11 and of
primitives are drawn side by side. The launcher reads only trees of
primitives: the host decodes and checks a gadget's tree
(`gadgets/gadget-ui-host/src/primitive_check.rs`) and the renderer in
`torchsnap-ui` draws it, with the launcher as the tree's owner (commands
to the gadget's session, the state of the actionables, images, the
clock). `gadget_view` loses its own drawing code; refactor it as widely as
the new structure needs. Both WIT packages, the SDK and `api = "0.12"` in
the manifests move to 0.12. From then on a gadget that sends a tree of API
0.11 shows nothing until it is moved.

The keyboard moves onto the stops of step 1.6
(`crates/torchsnap-ui/src/primitive/stops.rs`: the walk, the active
stop, the neighbour search, the keys the field gives up), which nothing
uses before this step: Tab over the stops, the selection per group and
the active group in `OpenedView`, each actionable reporting its bounds
after layout, the search field giving up the active group's keys in
place of the `GRID_COLUMNS` rule (`launcher/actions.rs`), and Ctrl+D and
Ctrl+U scrolling the `div` marked `scroll_from_field`.

## Done when

- One tree per primitive is drawn through the launcher, and a 0.11 gadget
  is refused at load.
- Tab, the arrows and the search field's keys move over the stops of a
  view with lone actionables, a tabgroup, a list, a grid, a scrolling
  `div` and a markdown link.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Write the shared components of the gadget UI](01M8DAX8HEX59XTTBH7C36BNSX-write-the-shared-components-of-the-gadget-ui.md)
