---
title: "Write the shared components of the gadget UI"
kind: feature
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Write the shared components of the gadget UI

Step 1.7 of `docs/spec/gadget-ui-plan.md`. List entry, `card`, facts, badge, group, empty state, status line, split with detail (facts footer, image at most a third of the row and 240 pt), button, divider, spacer, code, progress, spinner, placeholders (one wait of 150 ms, still under Reduce Motion) and dialog frame, each generic over `Ui`, with their heights as constants.

## Done when

- Each component's tree is tested, and each is drawn by the renderer.
- The code component is a `virtual_list` with one text line per row (the measurement of step 1.1).

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Collect tab stops and route the keys of the search field](01M8DAX8G3YT43A75VY66JX1YF-collect-tab-stops-and-route-the-keys-of-the-search-field.md)
