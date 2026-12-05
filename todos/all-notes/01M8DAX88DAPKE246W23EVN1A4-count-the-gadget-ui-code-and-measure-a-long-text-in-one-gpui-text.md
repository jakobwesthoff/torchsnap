---
title: "Count the gadget UI code and measure a long text in one GPUI text element"
kind: chore
component: project
origin: discussion
tags: [gpui-rewrite]
---
# Count the gadget UI code and measure a long text in one GPUI text element

Step 1.1 of `docs/spec/gadget-ui-plan.md`. A counting script in `tools/` counts non-blank lines without test files, comments included and also without them, for `gadgets/gadget-ui/src`, `gadgets/gadget-ui-host/src`, `crates/torchsnap-app/src/windows/launcher/gadget_view/`, the launcher files that handle gadget trees and the `torchsnap-ui` parts the primitives replace. A measurement compares a long text (128 000 characters in several thousand lines) in one GPUI text element inside a scrolling `div` with the windowed code view.

## Done when

- The script is committed and its first count is recorded in the plan todo.
- The measurement's numbers are presented to Jakob, who decides whether `text` gets windowing for the code component.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
