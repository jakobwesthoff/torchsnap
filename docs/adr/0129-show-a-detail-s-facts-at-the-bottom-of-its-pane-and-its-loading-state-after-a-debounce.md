# 129. Show a detail's facts at the bottom of its pane and its loading state after a debounce

Date: 2026-11-23

## Status

Accepted

Amends [125. Draw large collections, grids, details and images in launcher
views](0125-draw-large-collections-grids-details-and-images-in-launcher-views.md)
(a detail pane keeps its facts at the bottom and draws its loading state
after a debounce; a pending image draws a loading box)

Amended by [140. Build gadget UI from layout primitives shared by host and SDK](0140-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)

## Context

ADR 125 draws the detail of the selected item in the second pane of a
split and, while the view has not answered the selection, a loading line.

## Decision

Facts at the bottom:

- A detail whose root is a vertical stack that ends in facts, with a divider
  before them or without, and has at least one node before that, is drawn
  in two parts. The facts form a footer of the pane at its natural height,
  under a hairline that the pane draws; a divider the gadget put before
  the facts is not drawn. The nodes before them take the rest of the
  height and scroll when they are taller. The stack's gap lies between the
  two parts and between the hairline and the facts. A detail of another
  shape is drawn as one piece.
- The facts of the footer are cells of a small label over its value, 128
  points wide with 24 points between cells of a row and 12 between rows.
  Cells wrap into further rows when they do not fit the width of the
  pane.
- A text, code or image in the body takes the room the body has. Code
  that is taller scrolls inside itself. Ctrl+D and Ctrl+U scroll the pane
  when it overflows, else the code in it.

Image box:

- A picture of a view stands whole and centred in its box, which is as wide
  as its column at 4:3 and at most as tall as the room. The box's tint
  shows in the margins of a picture that is not 4:3. A picture with the
  fit `Cover` fills the box and crops around its middle.
- A box the room caps is narrower than its column and takes its place from
  the align of the stack it stands in: at the start by default, in the
  middle or at the end when the gadget aligns the stack so. The model gives
  an image no size of its own.
- In a horizontal stack, every child with an image somewhere below it,
  through vertical stacks and groups at any depth, takes at most a third of
  the row and at most 240 points. The item shrinks when several share the
  row, stays at the top whatever the stack's align, and the image in it
  takes the item's width as in a column. The siblings share the rest of the
  row and a text among them wraps in its share. A row with an image below
  it is as wide as its column. An image with no horizontal stack above it
  keeps the column rule.

Loading state:

- One component in `torchsnap-ui` draws every loading state of a view.
  It draws nothing until the wait has lasted 150 ms, and the wait starts
  when the state is first drawn.
- The detail pane draws it as an outline of the coming detail: lines of
  text above and facts below. A pending image draws it as a tinted box.
  An image the decode refused, or one that has no source in the tree,
  keeps a still tinted box.
- A shimmer, one highlight band across the whole state, runs while it
  shows. Under the system's Reduce Motion setting no band is drawn and
  no frame is asked for.
- The clipboard history sends no detail while the preview of a copied
  image is made, so the host draws the loading state. The launcher's busy
  indicator and list stand-ins keep their look and share only the
  skeleton's opacity with the component.

## Consequences

- A detail that ends in facts shows no scrollbar when its content fits.
- `with_detail(list, None)` and a detail for another item than the
  selected one draw the loading state after 150 ms, not at once.
