---
title: "Count the gadget UI code and measure a long text in one GPUI text element"
kind: chore
component: project
status: needs-discussion
origin: discussion
tags: [gpui-rewrite]
---
# Count the gadget UI code and measure a long text in one GPUI text element

Step 1.1 of `docs/spec/gadget-ui-plan.md`. A counting script in `tools/` counts non-blank lines without test files, comments included and also without them, for `gadgets/gadget-ui/src`, `gadgets/gadget-ui-host/src`, `crates/torchsnap-app/src/windows/launcher/gadget_view/`, the launcher files that handle gadget trees and the `torchsnap-ui` parts the primitives replace. A measurement compares a long text (128 000 characters in several thousand lines) in one GPUI text element inside a scrolling `div` with the windowed code view.

## Findings

- 2026-11-27: `tools/count-gadget-ui-code` and its test are committed; the
  first count (19 417 lines, 15 977 without comments) is in the plan todo.
- 2026-11-27, measured on mother (Linux, Intel UHD 630, wgpu headless
  renderer, dev profile at opt-level 1): 5 000 lines of 164 000 characters
  in a 600 x 400 pt window, three rounds. One GPUI text element in a
  scrolling `div`: a capture (window, first frames, image) of 316 to
  405 ms and 6.4 ms per further frame. The windowed code view (today's
  `VirtualList` of lines): a capture of 72 ms and 0.3 ms per frame. The
  measurement test is kept in the logbook,
  `~/playground/2026_11_25_torchsnap-rewrite-linux/tools/measure_long_text.rs`.
- Waits for Jakob: whether `text` gets windowing, or the code component
  keeps a virtual list of lines.

## Done when

- The script is committed and its first count is recorded in the plan todo.
- The measurement's numbers are presented to Jakob, who decides whether `text` gets windowing for the code component.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
