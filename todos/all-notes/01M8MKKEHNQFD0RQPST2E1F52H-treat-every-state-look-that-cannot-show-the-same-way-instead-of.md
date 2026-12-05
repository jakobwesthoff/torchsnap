---
title: "Treat every state look that cannot show the same way, instead of refusing only a div's pressed look outside an actionable"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Treat every state look that cannot show the same way, instead of refusing only a div's pressed look outside an actionable

A look or colour for a state takes the state from the nearest actionable
above. Outside every actionable most of them can never show, and a
spinning icon cannot show its pressed colour either. The host refuses
exactly one of these cases, a `div` whose look has `pressed` outside an
actionable, and silently ignores all the others, including the same
`pressed` set as a text's or icon's `color_in`. One rule for all of them,
either way round, is simpler to state, to check and to learn.

## Finding

- The one refusal: `gadgets/ui-kit/src/stops.rs` lines 524 to 530
  (`props.look.pressed.is_some()` outside `Leaf::Actionable` refuses with
  `Placement::PressedOutsideActionable`, variant at line 278, message at
  line 357); tests `gadgets/ui-kit/src/stops_tests.rs` lines 563 to 602 and
  `gadgets/gadget-ui-host/src/primitive_check_tests.rs` line 73. The spec,
  "States": "the host refuses a `div` with a `pressed` look outside every
  actionable".
- Ignored without a word, by the same reasoning (no actionable, no
  state):
  - a `div`'s `hover` look outside an actionable (spec: "A `hover` look
    stands on any `div`; outside an actionable nothing shows it";
    `crates/torchsnap-ui/src/primitive/look.rs` `pointer_group` returns `None`, line 94);
  - a `div`'s `focused` and `disabled` looks outside an actionable (the
    context's `ActionableState` is the default there); `selected` does
    show outside an actionable, but only in a list's placeholder, which
    the renderer draws selected itself (`crates/torchsnap-ui/src/primitive/collection.rs`, around
    line 711);
  - `color_in.pressed` and `color_in.hover` of a `text`, `time` or `icon`
    outside an actionable: the walk checks only `DivProps::look`;
  - `color_in.pressed` of an icon under a spinning `animate`:
    `crates/torchsnap-ui/src/primitive/icon.rs` lines 51 to 56, with a `TODO` that GPUI cannot
    rotate an SVG that has an id. The spec says "A spinning icon takes no
    `pressed` colour".

## Why it is worth less than it costs

The case served by the one refusal: an author who writes a pressed look
on a `div` that nothing presses. The same author writing the same
mistake as a `hover` look, a `focused` look or a text's pressed colour
gets no message. The rule costs a `Placement` variant, its message, four
tests and two spec sentences, and still leaves most of the class
unchecked; a reader of the spec has to learn which state is refused
where.

## Proposal

Pick one of two consistent rules:

1. Refuse them all (ADR 50 (send the gadget UI tree as strict JSON), "the host repairs nothing"): the stop walk,
   which knows where actionables stand, refuses any state look or
   `color_in` state outside an actionable, with `selected` allowed in a
   placeholder, and the host check refuses `color_in.pressed` on an icon
   under a spin. One `Placement::StateOutsideActionable { state }`
   replaces `PressedOutsideActionable`; the kit's components must be
   checked not to set such looks (the list entry's `selected` look sits
   inside the row's actionable).
2. Refuse none: drop `PressedOutsideActionable`, its message and tests,
   and write one spec sentence: "a state look or colour outside an
   actionable, and a pressed colour on a spinning icon, never shows".

Option 1 gives authors a message for every such mistake at the cost of
a slightly larger walk; option 2 removes code. Jakob's round 82 answer
on `pressed` without `hover` ("dokumentieren und loggen") leans to
documenting.

## Effort and risk

Small either way. Option 1 needs a sweep of the bundled gadgets' trees
(the screenshot trees of the stories too) for looks that would now be
refused. No pixels change.

## To assess

- Refuse all, or refuse none?
- With option 1: is a `hover` look on a `div` outside an actionable
  maybe wanted later (a tooltip area)? Then it stays allowed and the spec
  says why.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small. Holds against the code.
- Correction: the review brief (`common.md`) records the round 82 decision as "a `pressed` look needs a `hover` look: documented and refused rather than supported". So the precedent is refusal, which also matches ADR 50 (the host repairs nothing). I would take option 1, refuse every state look or `color_in` state outside an actionable (with `selected` allowed in a placeholder), after the sweep of the kit and the bundled trees the todo asks for.
- Do with 01M8MK95XH.
- Sweep of 2026-12-05: `docs/spec/gadget-ui.md`, "States", now allows "a `pressed` look or colour with or without a `hover` one", so the round 82 precedent of refusing a `pressed` look without `hover` is no longer in the spec. Check the precedent before choosing option 1.

## Relations

- Relates to: [Make spin a field of the icon primitive instead of an animate only an icon may stand in](01M8MK95XH3KJQA1ZYCZK12SQ1-make-spin-a-field-of-the-icon-primitive-instead-of-an-animate-only-an.md)

Found by Opus in the review of 2026-11-29 (rendering).
