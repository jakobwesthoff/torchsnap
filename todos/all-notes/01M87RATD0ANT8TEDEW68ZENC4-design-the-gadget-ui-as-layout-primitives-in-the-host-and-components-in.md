---
title: "Design the gadget UI as layout primitives in the host and components in the SDK"
kind: investigation
component: gadget-sdk
impact: high
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Design the gadget UI as layout primitives in the host and components in the SDK

Gadget views are to be built from layout primitives the host renders,
with the higher components shared by host and SDK. The design was settled
with Jakob in asqr rounds on 2026-11-26 and 2026-11-27, and Jakob
reviewed it section by section. The result is `docs/spec/gadget-ui.md`,
ADR 78 and `docs/spec/gadget-ui-plan.md`. The specification lists nothing
as open any more.

## What remains

- Turn the steps of the plan into todos with a *Part of* line to a plan
  todo, then close this investigation.
- Phase 0 of the plan comes first: remove `vocabulary.json` and the tree
  rules of the released-API check.

## Decisions

- 2026-11-26 to 2026-11-27, Jakob: every decision in
  `docs/spec/gadget-ui.md` and ADR 78. The lead's ledger with the round
  of each decision is in the logbook
  `~/playground/2026_11_25_torchsnap-rewrite-linux/design/ui-primitives/decisions.md`.
- 2026-11-27, Jakob: code size has no fixed budget. Count before and
  after with one method and report; clean architecture goes before code
  size, but nothing grows without need. Baseline on 2026-11-26
  (non-blank, non-test lines): `gadgets/gadget-ui/src` 5 741,
  `gadgets/gadget-ui-host/src` 4 793,
  `crates/torchsnap-app/src/windows/launcher/gadget_view/` 4 138.
- 2026-11-27, Jakob: settings pages get an item type `view` after the
  conversion, tracked in
  `01M8D9K4EDFDZ0RMV01GZKMMPN-let-a-gadget-settings-page-show-views-of-primitives.md`.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Relates to: [Let a list row show more of its entry, up to a row the gadget lays out itself](01M854WZA8CM6QVBKXR93ABYKC-let-a-list-row-show-more-of-its-entry-up-to-a-row-the-gadget-lays-out.md), which a list row built from primitives answers
