# 134. A section owns the content inset of its children

Date: 2026-12-01

## Status

Accepted

## Context

The pages of Torchsnap's Settings are made of sections. A section is a card
with rounded corners and an optional title. Its children stand below each
other, with a thin line between two of them. A child is often a row with a
label and a control, but it can also be a note, a line of buttons or a view
that a gadget describes.

Each child needs some room between itself and the edge of the card. If every
child brings that room itself, the contents of one card soon don't line up.
A row may stand 16 points from the edge, a gadget's view touch it and a line
of text stand at 32.

## Decision

The section gives every child its room, the inset: 16 points at the sides
and 10 above and below. The line between two children lies outside the
inset, so it runs across the whole card.

A child brings no outer spacing of its own. This also holds for a component
that gadgets use in their views, such as `status_line`, a line of quiet
text. The place that holds it sets the room around it.

There are no exceptions. A child can neither choose another inset nor turn
it off to reach the edge of the card.

## Consequences

- A new kind of child lines up with the others without doing anything for
  it.
- The inset is part of a row's height. A plain row takes at least 44 points
  in the card, so the row itself has 24 of them between the insets.
- A launcher view has no section around it. A gadget that wants a
  `status_line` set off from the edge there adds the padding in its view.
- A child that has to reach the edge of the card, such as a picture over the
  full width, needs a new decision. The idea is kept in the todo
  `01M8RVHG5Y5W24CX71DFN0G4RZ-let-a-section-child-reach-the-card-edge-with-a-full-bleed-placement.md`.
