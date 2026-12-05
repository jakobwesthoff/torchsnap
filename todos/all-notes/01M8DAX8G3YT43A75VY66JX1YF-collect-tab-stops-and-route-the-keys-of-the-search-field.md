---
title: "Collect tab stops and route the keys of the search field"
kind: feature
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Collect tab stops and route the keys of the search field

Step 1.6 of `docs/spec/gadget-ui-plan.md`. One walk collects the `TabStop` list with its one rule; Tab moves over the stops; arrows move inside a stop by the members' bounds or by index; the active group takes its keys from the search field, which replaces the grid rule of `GRID_COLUMNS`; `scroll_from_field` scrolls one marked `div` with Ctrl+D and Ctrl+U. A scrolling `div` already tracks a focus handle kept under its key path (`crates/torchsnap-ui/src/primitive/div.rs`); the walk makes it a stop.

## Done when

- The walk, the neighbour search and the keys the field gives up are tested on rows, columns and grids.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
