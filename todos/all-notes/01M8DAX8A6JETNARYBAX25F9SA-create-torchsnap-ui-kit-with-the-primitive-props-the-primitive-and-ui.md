---
title: "Create torchsnap-ui-kit with the primitive props, the Primitive and Ui traits and the SDK backend"
kind: feature
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Create torchsnap-ui-kit with the primitive props, the Primitive and Ui traits and the SDK backend

Step 1.2 of `docs/spec/gadget-ui-plan.md`. The GPUI-free crate `torchsnap-ui-kit` in `gadgets/ui-kit` holds the props of every primitive, each implementing `Primitive` (serde, `Default`, `deny_unknown_fields`, the wire name, the key, `check`), the `Ui` trait, the `primitives!` macro (name, shape, props) and the SDK backend whose `Node` is the wire node. The architecture test lets `torchsnap-ui` use it.

## Done when

- Every primitive round-trips through JSON in the `{"div": {…}}` format.
- An unknown field and an unknown primitive are refused; `check` reports values outside their bounds.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Count the gadget UI code and measure a long text in one GPUI text element](01M8DAX88DAPKE246W23EVN1A4-count-the-gadget-ui-code-and-measure-a-long-text-in-one-gpui-text.md)
