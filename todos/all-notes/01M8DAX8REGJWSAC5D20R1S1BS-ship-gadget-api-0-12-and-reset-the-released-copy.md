---
title: "Ship gadget API 0.12 and reset the released copy"
kind: chore
component: gadget-sdk
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Ship gadget API 0.12 and reset the released copy

Step 3.2 of `docs/spec/gadget-ui-plan.md`: both WIT packages, the SDK and `api = "0.12"` in the manifests; the copy in `gadgets/released-api/` becomes the live 0.12 contract with an empty `accepted-breaks.toml`, and the fallback of the release check in `just/release.just` points at the commit of that reset.

## Done when

- The released-API check passes against the reset copy, and a 0.11 gadget is refused at load.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Remove the API 0.11 node kinds](01M8DAX8PYPQD0RBADJPAQXTZ3-remove-the-api-0-11-node-kinds.md)
