# 115. Round the first and last child at the corners of a rounded div in the renderer

Date: 2026-12-01

## Status

Accepted

## Context

GPUI clips the content of a box with a rectangle, the padding box. A
rounded box with `overflow: hidden` therefore does not cut its children at
the curve, and a child that fills the box at a corner paints square over
it. The selected row at the top or bottom of a kit `group` did: its
selection fill and accent bar stood out of the group's 8 point corner.

GPUI has no rounded mask, and adding one would change GPUI in all three of
its shader sets. The kit's `Style` has one radius for all four corners, so
a radius per corner on the wire would change the gadget API.

## Decision

The `div` renderer hands the inner curve of its corners to the children
that stand in them, and a child rounds its own corners to it. The wire is
unchanged.

- A `div` that is not a scroll container hands each corner `c` the radius
  `max(own_c, inherited_c) - max(border width of the two sides next to c)`,
  never below 0. `own_c` is its radius in its current state, `inherited_c`
  the corner it received itself. A side with a border counts even when the
  border is `clear`. A `full` radius counts as 0, since its size is known
  only after layout. Every `div` with a radius does this, whether it clips
  or not.
- Only children that stand in a corner take it. The `div` must be a flex
  line that does not wrap and has `align` `stretch`, and the padding on
  both sides next to the corner must be zero. In a column the first child
  then takes the top corners and the last child the bottom ones. In a row
  the first takes the left corners and the last the right ones. A lone
  child takes all four, a middle child none. Gap and row gap play no part.
  A grid hands nothing, as span and start decide which cell is at a corner.
- A child takes corners only if it fills the box across the axis: a `div`
  whose size and maximum across the axis are `auto` or a share of at least
  1, an `actionable`, a `tabgroup` or a pulsing `animate` whose child does,
  and an `image`. Text, time, icon and markdown have no fill at the edge.
  A list or grid places its rows absolutely and scrolls them, a sliding
  `animate` moves its child and an `overlay` is out of the flow, so none
  of them takes corners.
- Per corner the larger radius wins, so a nested box stays inside the
  curve of the box that clips it, and a child with a rounder radius of its
  own keeps it.
- `Context` carries the corners (`Context.corners`). `Context::child`
  resets them, so a collection item and an overlay start square, and the
  `div` sets them per child. `only_child` and the tabgroup pass them on,
  which carries them through an `actionable`, a tabgroup and a pulse.
- An `image` rounds its picture and its placeholder to the corners it
  received. An icon takes none.
- The rule lives in `crates/torchsnap-ui/src/primitive/corners.rs`:
  `Handed` computes what a `div` hands on and which child takes it, and
  `round` applies corners to an element.

Left out:

- Free room along the axis. A `justify` other than `start`, or a box taller
  than its children, is not known before layout, so the last child gets the
  end corners of the box even where it stops short. In a box of fixed
  height the last child gets rounded end corners inside the box and
  nothing pokes out.
- A scroll container hands nothing, and its content ignores the corners
  it inherited.
- Wrapping lines and grids.
- An `overlay` as the last child. It takes the last position, and its scrim
  covers the box.
- A hover or pressed look with a radius of its own, since GPUI's
  refinement replaces all four corners. No kit look sets one.
- Plain GPUI containers of the host, such as the launcher card, a section
  and the result row. Where such a container needs it, the host hands a
  tree its corners itself (`TreeElement::in_corners`): the launcher's
  results panel does so for a last result row with no footer below it
  (2026-12-02).
- The focus ring, unchanged. It lies 4 points outside the border box, and
  a clipping ancestor closer than that cuts it.

## Consequences

The kit `group` shows its selected first or last row inside its corners,
the fill and the accent bar following the curve. Any gadget `div` with a
radius gets the same for its first and last child that fill it, without a
change of its tree.

The corner fringe, a line of the box's fill between a child and a rounded
border, is a separate problem
(`01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md`).
It is now also visible at the rounded corners of a selected row.

A host that draws a rounded box from plain GPUI elements hands no corners
down.
