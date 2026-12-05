---
title: "Scroll the first scrolling div from the search field instead of a flag that at most one div may carry"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Scroll the first scrolling div from the search field instead of a flag that at most one div may carry

Ctrl+D and Ctrl+U in the search field scroll one part of a view: the scrolling `div` that carries the wire flag `scroll_from_field`, or without one the first list marked `reading`. The flag may stand on one `div` per tree, so the stop walk tracks marked divs inside and outside an overlay and refuses a second one. Its one setter is the kit's `scroll_area`, which always sets it. "The first scrolling `div` in tree order" names the same `div` in every view that exists and needs no flag and no rule.

## Finding

- Wire: `DivProps::scroll_from_field` (`gadgets/ui-kit/src/primitives.rs:67-70`), with a check that only a vertically scrolling `div` takes it (263 to 266).
- Walk: `gadgets/ui-kit/src/stops.rs`: `FieldScroll { marked, first_reading }` kept twice, for the tree and for the overlay (329 to 337, 356 to 357, 372 to 379), `Placement::SecondScrollFromField` (207, 291), the branch at 470 to 477, and `stop_kind` treating a marked `div` as a stop kind (663).
- The one setter: `scroll_area` (`gadgets/ui-kit/src/components/frames.rs:245`). `rg scroll_from_field gadgets crates` finds no gadget that sets it by hand.
- Readers: `torchsnap_ui::primitive::stops::scroll_from_field` and `ViewKeyboard` (`windows/launcher/view_keyboard.rs:33-35, 73, 146, 156`).
- Tests: 11 mentions in `stops_tests.rs`, 4 in `wire_tests.rs`, a case in `stops_cases.json`. The spec has a paragraph ("A scrolling `div` can mark itself `scroll_from_field`, at most one per view ...") and the scroll area's "a view holds at most one".

## Why it is worth less than it costs

The flag serves a view with two scrolling divs whose author wants the field to scroll the second one. No view has two today, and the rule it brings ("at most one scroll area per view", since the component always sets the flag) forbids exactly the layout in which a choice would matter: a view with two scroll areas is refused.

## Proposal

The field scrolls the first scrolling `div` in tree order (inside the overlay while one shows), else the first `reading` list. Remove the prop, its check, `marked`, `SecondScrollFromField` and the spec's "at most one" sentences. A view may then hold several scroll areas; Tab reaches the others.

If the keyboard model changes as proposed in `01M8MJVE7T5047FSDNZJ04FS57` (a current stop the host keeps), Ctrl+D and Ctrl+U could scroll the current stop when it scrolls, and the first one otherwise.

What it loses: an author cannot point the field's scroll keys at a `div` that is not the first. If that is ever needed, order in the tree is the lever.

## Effort and risk

Small. A wire field goes, before the 0.12 snapshot. Check the clipboard view (one scroll area, unchanged behaviour).

## To assess

- Is "first in tree order" right for a detail on the left of a list, or should it be "first that is not inside the active stop"?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Wire change of 0.12.
- More places than listed change: `gadget-ui-host/src/primitive_check.rs:528`, `ui-kit/src/commands.rs:64`, `docs/spec/gadget-ui.md` (444, 548, 649), ADR 0102 line 98, `docs/Gadget-Architecture/02-data-types.md:480`, `docs/spec/gadget-ui-plan.md:143`.
- Batch with the other tree wire changes.
