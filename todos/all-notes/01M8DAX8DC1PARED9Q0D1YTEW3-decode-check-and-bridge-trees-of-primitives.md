---
title: "Decode, check and bridge trees of primitives"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Decode, check and bridge trees of primitives

Step 1.4 of `docs/spec/gadget-ui-plan.md`. `gadgets/gadget-ui-host` decodes and checks trees of primitives (strict decode, `Caps::HOST`, `check` per type, the `tabgroup` rules, `spin` only around an icon); the bridge in the launcher renders them through the GPUI backend, one macro-generated arm per primitive.

## Done when

- The placement rules and diagnostics are tested, and one tree per primitive renders through the bridge.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Build the GPUI backend of the primitives in torchsnap-ui](01M8DAX8C1FH326BB1NDJBJ28D-build-the-gpui-backend-of-the-primitives-in-torchsnap-ui.md)
