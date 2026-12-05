---
title: "Move the bundled gadgets to the primitives"
kind: refactor
component: gadgets
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Move the bundled gadgets to the primitives

Step 2.3 of `docs/spec/gadget-ui-plan.md`. Calculator, emoji picker (its grid takes all four arrows from the search field), hello world, bangs, open URL, awake, ZeroTier and the gadget template, each in a commit of its own. A gadget that only sends result rows changes only for the API version.

## Done when

- Every bundled gadget builds and passes its tests on the primitives.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Build the clipboard view from primitives](01M8DAX8M22JB8HSC5AHZE2V5N-build-the-clipboard-view-from-primitives.md)
