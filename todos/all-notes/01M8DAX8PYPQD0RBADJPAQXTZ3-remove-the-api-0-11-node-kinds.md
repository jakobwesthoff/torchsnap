---
title: "Remove the API 0.11 node kinds"
kind: refactor
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Remove the API 0.11 node kinds

Steps 4.1 and 4.2 of `docs/spec/gadget-ui-plan.md`: the old node kinds, their builders, their validator rules and the launcher code that drew them, and the `content` root; then the copy in `gadgets/released-api/` becomes the live 0.12 contract with an empty `accepted-breaks.toml`, and the fallback of the release check in `just/release.just` points at the commit of that reset.

## Done when

- No API 0.11 node kind is left in `gadget-ui`, `gadget-ui-host` or the launcher.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Move the bundled gadgets to the primitives](01M8DAX8NGX3WFS15GAJ06EH7Y-move-the-bundled-gadgets-to-the-primitives.md)
