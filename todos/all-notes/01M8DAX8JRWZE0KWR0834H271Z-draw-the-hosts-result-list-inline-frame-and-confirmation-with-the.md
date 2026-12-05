---
title: "Draw the host's result list, inline frame and confirmation with the shared components"
kind: refactor
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Draw the host's result list, inline frame and confirmation with the shared components

Step 3.1 of `docs/spec/gadget-ui-plan.md`. The result list draws its rows with the shared list entry, the inline frame is a `card`, and the confirmation of destructive actions is an `overlay` with the dialog frame whose two buttons are one tabgroup.

## Done when

- Screenshots of the result list, the inline and the confirmation are compared before and after.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Switch the launcher to trees of primitives and ship gadget API 0.12](01M8DAX8REGJWSAC5D20R1S1BS-switch-the-launcher-to-trees-of-primitives-and-ship-gadget-api-0-12.md)
