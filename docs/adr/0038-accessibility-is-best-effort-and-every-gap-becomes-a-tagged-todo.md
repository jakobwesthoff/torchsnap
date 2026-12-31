# 38. Accessibility is best effort and every gap becomes a tagged todo

Date: 2026-11-15

## Status

Accepted

Amended by [67. Draw one title bar for the auxiliary windows](0067-draw-one-title-bar-for-the-auxiliary-windows.md): the drawn window buttons of the title bar are no tab stops.

## Context

GPUI hands an element to assistive technology only when it has an id and
a role, and a control without visible text also needs a label. The GPUI
build of Torchsnap draws every control itself (ADR 0033), so none of
them is accessible unless its component makes it so. No VoiceOver pass
is part of the gates.

## Decision

- Each interactive component of `torchsnap-ui` sets a role. A component
  with no visible text naming it takes an `aria_label` as a required
  constructor argument. The helper is `a11y.rs`.
- Every interactive component is a tab stop, shows a focus ring when
  focused from the keyboard, and activates on Space or Enter. Windows are
  complete by keyboard. The drawn window buttons of the title bar are the
  exception: they are not tab stops and keep their role and their labels
  (ADR 67).
- A component test asserts the role and the label, and one asserts the
  tab stop and the ring. The tab order of each form window has a test.
- There is no VoiceOver gate. A gap that cannot be closed cheaply becomes
  a todo tagged `accessibility`.

## Consequences

- Controls without a visible label cannot be built without a name.
- GPUI builds the accessibility tree only while assistive technology is
  connected, so tests check what a component passes to GPUI and not the
  tree.
- Gaps accumulate as todos until someone runs a VoiceOver pass.
