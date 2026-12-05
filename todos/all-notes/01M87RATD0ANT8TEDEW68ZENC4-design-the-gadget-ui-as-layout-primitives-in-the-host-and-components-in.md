---
title: "Design the gadget UI as layout primitives in the host and components in the SDK"
kind: investigation
component: gadget-sdk
status: needs-discussion
impact: high
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Design the gadget UI as layout primitives in the host and components in the SDK

Gadget views are to be built from layout primitives the host renders,
with the higher components shared by host and SDK. The design was settled
with Jakob in eleven asqr rounds on 2026-11-26 and 2026-11-27. The result
is `docs/spec/gadget-ui.md` and ADR 0078, and the order of the work is in
`docs/spec/gadget-ui-plan.md`. Nothing is built before Jakob has read the
specification and the ADR.

## What remains

- Jakob's review of `docs/spec/gadget-ui.md`, ADR 0078 and the plan.
- The points the specification lists under "Not yet decided": the names
  of the trait methods, props and fields; the spacing steps; the bounds of
  `row_height` and `section_height`; whether `time` takes text props; the
  name and place of the GPUI-free crate; whether hovering a row selects
  it; scrolling a box from the search field (today Ctrl+D and Ctrl+U for
  the detail, ADR 0106); which looks of the API 0.11 detail pane (facts
  footer, image width in stacks) the shared components keep; whether
  placeholders wait and follow Reduce Motion.
- Two questions Jakob asked in the last round, answered in chat on
  2026-11-27: what `section_height` is and what `accepted-breaks.toml` is.

When the review is done, the plan's steps become todos with a *Part of*
line to a plan todo, and this investigation is closed.

## Decisions

- 2026-11-26 to 2026-11-27, Jakob: every decision in
  `docs/spec/gadget-ui.md` and ADR 0078. The lead's ledger with the round
  of each decision is in the logbook
  `~/playground/2026_11_25_torchsnap-rewrite-linux/design/ui-primitives/decisions.md`.
- 2026-11-27, Jakob: code size has no fixed budget. Count before and
  after with one method and report; clean architecture goes before code
  size, but nothing grows without need. Baseline on 2026-11-26
  (non-blank, non-test lines): `gadgets/gadget-ui/src` 5 741,
  `gadgets/gadget-ui-host/src` 4 793,
  `crates/torchsnap-app/src/windows/launcher/gadget_view/` 4 138.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Let a list row show more of its entry, up to a row the gadget lays out itself](01M854WZA8CM6QVBKXR93ABYKC-let-a-list-row-show-more-of-its-entry-up-to-a-row-the-gadget-lays-out.md), which a list row built from primitives answers
