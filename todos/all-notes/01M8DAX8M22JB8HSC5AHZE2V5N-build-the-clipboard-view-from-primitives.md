---
title: "Build the clipboard view from primitives"
kind: refactor
component: gadgets
status: blocked
origin: discussion
tags: [gpui-rewrite]
---
# Build the clipboard view from primitives

Step 2.2 of `docs/spec/gadget-ui-plan.md`. `crates/torchsnap-builtin-gadgets/src/clipboard/view.rs` builds its view from primitives and shared components; its list entries have the title in `sm` (12 px) and the subtitle in `xs` (11 px).

## Done when

- Screenshots of the clipboard view are compared before and after, and todo 01M854WZ is closed.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Depends on: [Draw the host's result list, inline frame and confirmation with the shared components](01M8DAX8JRWZE0KWR0834H271Z-draw-the-hosts-result-list-inline-frame-and-confirmation-with-the.md)
- Relates to: [Let a list row show more of its entry, up to a row the gadget lays out itself](01M854WZA8CM6QVBKXR93ABYKC-let-a-list-row-show-more-of-its-entry-up-to-a-row-the-gadget-lays-out.md), closed with this step
