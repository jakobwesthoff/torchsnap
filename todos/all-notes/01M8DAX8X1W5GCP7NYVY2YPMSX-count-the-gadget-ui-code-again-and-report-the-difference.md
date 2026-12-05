---
title: "Count the gadget UI code again and report the difference"
kind: chore
component: project
origin: discussion
tags: [gpui-rewrite]
---
# Count the gadget UI code again and report the difference

Step 4.4 of `docs/spec/gadget-ui-plan.md`: `tools/count-gadget-ui-code` counts its default places, and the difference per place against the count of 2026-11-27 in the plan todo goes to Jakob. The default places are those of step 1.1 plus `gadgets/ui-kit/src`, without the launcher's `gadget_view/` and `view_stops.rs`, which `8640c595` deleted, and with `view_owner.rs`, `view_keyboard.rs` and `view_excerpts.rs`, which it added, and torchsnap-ui's `primitive/`, which draws the trees `gadget_view/` drew. The count does not wait for the docs pass.

## Done when

- The report is in the plan todo.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
