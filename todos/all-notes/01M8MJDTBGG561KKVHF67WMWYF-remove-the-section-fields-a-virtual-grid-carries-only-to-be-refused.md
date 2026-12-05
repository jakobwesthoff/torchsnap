---
title: "Remove the section fields a virtual grid carries only to be refused"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Remove the section fields a virtual grid carries only to be refused

`VirtualGridProps` has the wire fields `sections` and `section_height`,
although a grid has no sections: the kit's check reports a grid that sets
`sections`, the host refuses it, and the renderer passes an empty slice.
The fields exist so that a rule can forbid them. Every wire type already
refuses unknown fields, so removing the two fields gives the same refusal
without a rule, a test or a cap check.

## Finding

- `gadgets/ui-kit/src/primitives.rs` lines 645 to 647 and 659 to 661: the
  fields, with the comments "A grid has no sections, so the host draws no
  header of this height" and "The host refuses a grid with sections; only
  a list has them".
- Same file, lines 714 to 719: `check` reports `sections` when not empty
  and still range-checks `section_height`; lines 720 to 727 pass both to
  `check_excerpt`, which then checks the order and bounds of sections that
  may not exist.
- `gadgets/gadget-ui-host/src/primitive_check.rs` line 344 counts a
  grid's sections against `caps.sections`, and lines 614 to 622 add their
  titles to the tree's text bytes.
- `gadgets/gadget-ui/src/excerpt.rs` line 278 hands a grid's `sections`
  to the excerpt cut, which merges sections past the cap (line 329).
- `crates/torchsnap-ui/src/primitive/virtual_grid.rs` lines 29 to 34: the
  renderer ignores both ("The host refuses a grid with sections",
  `sections: &[]`).
- `gadgets/ui-kit/src/components/collections.rs` lines 123 and 127: the
  `Grid` component always writes `None` and an empty list.
- Tests that hold the rule: `wire_tests.rs` line 652
  (`check_reports_a_grid_with_sections`), `primitive_check_tests.rs` line
  636 (`a_grid_with_sections_is_refused`).
- The spec repeats it twice ("A grid has no sections: the host refuses a
  grid with `sections`").

## Why it is worth less than it costs

The case served is a gadget that hand-writes a grid node with sections,
bypassing the `Grid` component, which cannot produce one. With the fields
gone, serde's `deny_unknown_fields` on `VirtualGridProps` refuses that
tree at decode with the field's path, which is the outcome the rule
produces today. The fields cost a check branch, two tests, a cap count, a
text-bytes term, an excerpt branch and two sentences of spec, all for a
value that is always empty.

## Proposal

Delete `sections` and `section_height` from `VirtualGridProps`. Give
`check_excerpt` the list's sections only (a grid passes none, or the
function splits into the excerpt bounds both share and the section rules
only a list has). Drop the grid arms in `primitive_check.rs` and
`excerpt.rs`, the two tests and the spec sentences; keep one decode test
that a grid with `sections` is an unknown field.

What changes for an author: the refusal reads as an unknown field instead
of "a grid has no sections; a list has them". The path still names the
node.

Alternative: if sections in a grid are planned (an emoji picker with
category headers is the obvious use), decide that instead and implement
them. The current state, a field that is defined and forbidden, is the
one option with no user.

## Effort and risk

Small. The wire loses two fields nobody can send today. Check the
excerpt cut's shared struct (`excerpt.rs` line 243) and the released-API
notes; the tree has no released copy.

## To assess

- Are grid sections wanted (emoji categories)? Then this todo turns into
  that feature and the refusal goes either way.
- Is the friendlier message worth keeping? If so, a custom `Deserialize`
  message is not needed: the docs of `Grid` can say it.

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Wire change of 0.12.
- If grid sections (emoji categories) are wanted, that is a feature todo of its own; it does not argue for keeping fields that are defined and forbidden. Batch with the other tree wire changes (01M8MK1T9H, 01M8MK37XA, 01M8MK95XH, 01M8MKKY17) before the 0.12 snapshot.
