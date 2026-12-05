# 113. A section owns the content inset of its children

Date: 2026-12-01

## Status

Accepted

## Context

A `Row` padded itself by 16 points sideways and 10 above and below. The
children of a settings section that were not rows, such as a statistics
tree, a view item's tree, a note or a button line, each carried a spacing
of their own or none. The statistics tree and the view item's tree stood
without an inset beside the rows, the status line of a view item stood at
32 points against 16 for the buttons, and the gadget rows, the page note,
the updates button line and the developer path line used 12 or 8 points
above and below.

## Decision

- `Section` wraps every child in a frame of 16 points sideways
  (`Section::INSET_X`) and 10 above and below (`Section::INSET_Y`). The
  hairline between two children stays outside the frames and spans the
  card.
- A child brings no spacing of its own. `Row` and `RowNote` lose their
  padding. `Row::HEIGHT` (44) and `Row::HEIGHT_WITH_DESCRIPTION` (62) stay
  the heights of a row in a section, so the row itself takes the height
  less the two insets.
- Every child stands in the same frame. The gadget rows, the `Item::Note`,
  the updates button line and the developer path line change to the 10
  points above and below.
- There is no per-child override and no full-bleed placement.
- `status_line` of the gadget kit has no padding, as `facts` has none. A
  launcher view draws straight into the card, so a view that wants the
  line inset pads it itself, as the Hello World gadget does.
- `TreeElement::inert` draws a tree that only shows. It replaces the
  private owners of the statistics tree and of the waiting rows.

## Consequences

A container decides the inset, and a child that needs none of it has no
way to opt out. A child that has to reach the card's edge needs a new
decision, filed as
`01M8RVHG5Y5W24CX71DFN0G4RZ-let-a-section-child-reach-the-card-edge-with-a-full-bleed-placement.md`.

`StatRow` pads itself and is not used in a section. In one it would double
its inset.

Gadgets that call `ui::status_line` stand 16 points further left on the
launcher than before until they pad the line themselves. The gadget API
0.12 is unreleased, so there is no version bump (ADR 0109).
