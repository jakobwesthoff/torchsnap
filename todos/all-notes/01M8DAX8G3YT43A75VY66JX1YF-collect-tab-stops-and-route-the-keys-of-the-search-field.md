---
title: "Collect tab stops and route the keys of the search field"
kind: feature
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Collect tab stops and route the keys of the search field

Step 1.6 of `docs/spec/gadget-ui-plan.md`. One walk collects the `TabStop` list with its one rule; Tab moves over the stops; arrows move inside a stop by the members' bounds or by index; the active group takes its keys from the search field, which replaces the grid rule of `GRID_COLUMNS`; `scroll_from_field` scrolls one marked `div` with Ctrl+D and Ctrl+U.

## Done when

- The walk, the neighbour search and the keys the field gives up are tested on rows, columns and grids.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Keep the scroll and focus state of primitives by key path](01M8DAX8EQ4KF9YDQKG8NCMMTK-keep-the-scroll-and-focus-state-of-primitives-by-key-path.md)
