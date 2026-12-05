---
title: "Weigh GPUI Kit on gpui-pre against our own UI components"
kind: investigation
component: ui
origin: discussion
tags: [gpui-rewrite, dependencies]
---
# Weigh GPUI Kit on gpui-pre against our own UI components

Jakob, 2026-11-24, expects that GPUI Kit (Longbridge's gpui-component,
renamed GPUI Kit, Apache-2.0) would save us a lot, also internally, and
wants its cost and gain worked out again. We carry 14 412 lines of our own
UI library (crates/torchsnap-ui: controls 3 411, text 1 621, layout 1 603,
scroll 1 104, list 696, overlay 590, markdown 456, image 445).

## Earlier decision (2026-11-15)

- Zed's own UI crates (`ui`, `theme`, `picker`, `fuzzy`, ...) are
  GPL-3.0-or-later; Torchsnap is MPL-2.0, so nothing is taken from them.
- GPUI Kit depends on `gpui-pre`, a weekly republication of Zed's GPUI
  crates, with an exact pin; adopting it means leaving our Zed git pin.
  A trial ran then (Kit 0.8.1 on gpui-pre 0.3.10).
- Rule then: no Kit dependency, copy small Apache-2.0 patterns where they
  fit (used for the console table's column layer).

## Questions

- What moving from the Zed git pin to `gpui-pre` costs and risks
  (update cadence, our patches or pins, build, the platform crates).
- Which of our components Kit would replace, and how close its look and
  behaviour can be brought to ours (Jakob: close, not identical, open to
  discuss); which Kit parts could serve as building blocks.
- Licence of the exact Kit version and everything it pulls in.
- Effect on the gallery (separate step) and on visual tests.

Result: replace / adopt partly / keep, with effort, for Jakob.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
