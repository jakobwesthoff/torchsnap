---
title: "Build the gadget UI from layout primitives shared by host and SDK"
kind: plan
component: gadget-sdk
impact: high
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Build the gadget UI from layout primitives shared by host and SDK

Coordinates the conversion of gadget UI to the layout primitives of
`docs/spec/gadget-ui.md` (ADR 78), as gadget API 0.12, in the order of `docs/spec/gadget-ui-plan.md`. The design
was settled and reviewed with Jakob on 2026-11-26 and 2026-11-27.

## Goal

The host renders the primitives, the shared components exist once for host
and SDK, every gadget and the host's own UI use them, and the API 0.11 node
kinds are gone.

## Steps

Done on 2026-11-27: phase 0 (the tree vocabulary out of the released-API
check), the screenshot harness on Linux (its emoji wait for a font), and
of phase 1 the count and the long-text measurement (the code component
is a `virtual_list` of lines), `torchsnap-ui-kit` with the tree type
`Primitive` and the props, the renderer in `torchsnap-ui` (its macOS
references wait in the Mac todo), and the strict check of trees on the
host. Landed in `8640c595`: the rest of phase 1 (the state of primitives
by key path with the scroll component, the tab stops and the keys of the
search field, the shared components), phase 2 (the launcher on trees of
primitives, gadget API 0.12), phase 3 (the host's own UI, the clipboard
and the bundled gadgets) and step 4.1 (the API 0.11 node kinds removed).
Dropped: step 4.2, the reset of the released copy, as the release
commit's `just api-snapshot` refreshes it and a new minor before 1.0 needs
no accepted breaks (ADR 119). Step 4.4, the count of the code, is below (2026-11-29). Step 4.3,
the gadget docs, was done on 2026-11-29.

## Code size

No fixed budget (Jakob, 2026-11-27): count before and after with one
method and report; clean architecture goes before code size, but nothing
grows without need. Baseline on 2026-11-26 (non-blank, non-test lines):
`gadgets/gadget-ui/src` 5 741, `gadgets/gadget-ui-host/src` 4 793,
`crates/torchsnap-app/src/windows/launcher/gadget_view/` 4 138.

The count of `tools/count-gadget-ui-code` on 2026-11-27, after phase 0
(lines, then lines without comments):

| Place | Lines | Without comments |
|---|---|---|
| `gadgets/gadget-ui/src` | 5 668 | 4 504 |
| `gadgets/gadget-ui-host/src` | 4 791 | 4 029 |
| `launcher/gadget_view/` | 4 138 | 3 486 |
| launcher `view.rs`, `view_stops.rs`, `view_panel.rs`, `view_stack.rs`, `inline_view.rs`, `confirm.rs` | 3 455 | 2 872 |
| `torchsnap-ui` parts (list row, badge, modal, loading, scroll view, code view) | 1 365 | 1 086 |
| total | 19 417 | 15 977 |

The count after the switch and the review fixes, 2026-11-29 at `9aa61435`
(the same tool and method; the places follow the code: `gadget_view/` and
`view_stops.rs` are gone, the renderer `torchsnap-ui/src/primitive/` and
the kit `gadgets/ui-kit/src` are new):

| Place | Lines | Without comments | Before |
|---|---|---|---|
| `gadgets/gadget-ui/src` | 2 412 | 1 812 | 5 668 / 4 504 |
| `gadgets/gadget-ui-host/src` | 2 034 | 1 668 | 4 791 / 4 029 |
| `gadgets/ui-kit/src` (new) | 5 083 | 3 971 | none |
| launcher: `view.rs`, `view_owner.rs`, `view_keyboard.rs`, `view_excerpts.rs`, `view_panel.rs`, `view_stack.rs`, `inline_view.rs`, `confirm.rs` | 3 628 | 2 940 | 7 593 / 6 358 (with `gadget_view/`, `view_stops.rs`) |
| `torchsnap-ui/src/primitive` (new renderer) | 4 129 | 3 130 | none |
| `torchsnap-ui` parts (badge, modal, loading, scroll view, code view; the list row is gone) | 907 | 694 | 1 365 / 1 086 |
| total | 18 193 | 14 215 | 19 417 / 15 977 |

So the gadget UI code is 6 % smaller (11 % without comments), with the
renderer, the kit and the shared stop walk now one implementation for
host and SDK instead of two.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
