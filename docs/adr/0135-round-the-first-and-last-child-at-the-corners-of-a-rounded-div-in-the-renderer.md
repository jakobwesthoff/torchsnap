# 135. Round the first and last child at the corners of a rounded div in the renderer

Date: 2026-12-01

## Status

Accepted

## Context

A gadget describes its interface as a tree of boxes, texts and other
building blocks, and the host, the part of Torchsnap that runs the gadgets,
draws it (ADR 83). A box is a `div`, and it can have round corners.

Such a box often holds rows that fill it from side to side, for example a
group of rows of which one is selected. GPUI, the UI framework, cuts off
what sticks out of a box, but only along a rectangle. So the coloured fill
of a selected first row shows its square corners outside the curve of the
box.

GPUI has no way to cut along a curve. Adding one means changing GPUI itself,
in all three sets of its shaders, the programs that draw on the graphics
card. The gadget can't fix it either, as it can give a box only one radius
for all four corners. A radius for each corner would change the gadget API.

## Decision

The code that draws a `div` passes the curve of its corners on to the
children that stand in them, and each of those rounds its own corners to
match. The gadget's tree stays as it is. The rule is in
`crates/torchsnap-ui/src/primitive/corners.rs`.

**Only a child that really fills a corner gets the curve.** The box has to
lay out its children in one line without wrapping, stretch them to its full
width or height, and have no padding at that corner. In a column the first
child then gets the two top corners and the last child the two bottom ones.
A single child gets all four. The child itself has to fill the box from side
to side, as another `div` or an image does. A text has no fill that could
stick out. A list that draws only its visible rows doesn't get the curve
either, as it scrolls them.

**The child gets the inner curve.** It sits inside the border of the box, so
its radius is that of the box less the width of the border. When a child has
a larger radius of its own, it keeps that one.

**A child passes the curve on.** When it is a `div` too, it does the same
for its own children. So a row deep inside nested boxes still fits the
outermost curve.

Some boxes pass no curve on:

- A box that scrolls, as its content moves past the corners.
- A grid, and a box that wraps its children. There the order of the children
  does not tell which one stands in a corner.
- A box with the radius `full`, as its size is known only after the layout.

## Consequences

- Every gadget gets this without changing its tree.
- The host also draws boxes directly with GPUI, without such a tree. They
  pass nothing on by themselves. The code that draws one and puts a tree
  into its corner hands the curve over with `TreeElement::in_corners`, as
  the launcher does for the last result row.
- When the children end before the box does, the last child still gets round
  corners, though it does not touch the curve. How much room is left is
  known only after the layout.
- A style for a hovered or pressed element that sets a radius of its own
  replaces all four corners, and the curve is lost.
- Where a box has a border and round corners, a thin line of its fill can
  show at the curve. A selected row that gets round corners has this too. It
  is a separate problem, described in the todo
  `01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md`.
