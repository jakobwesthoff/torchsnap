# 111. Let the layout engine size everything drawn inside the window

Date: 2026-11-24

## Status

Accepted

## Context

The clipboard detail cut its last rows. Its code block took a height the
launcher computed (the page of rows minus constants for borders, padding,
gap and the facts), and the detail read the list pane's width as the
width of the whole split, so the facts were estimated in one column and
the room came out 50 points short. The tests passed a room of their own
and did not see it.

A review of `torchsnap-app` and `torchsnap-ui` found 18 places where a
view element gets a size from arithmetic where the layout engine can
produce it: a room handed down and capped by (the gadget detail, the
split's upper part, images, scroll areas, the code block), a card height
summed from constants and passed down as a fixed height, and two small
offsets.

## Decision

The UI does not compute layout geometry that the layout engine can
produce. Everything drawn inside a window is sized by flex, percentage
and aspect-ratio layout.

A box that must not be taller than its parent takes a percentage maximum
height. A percentage resolves under a box with a height of its own and
under a flex item the layout has sized, one level down, so a picture, a
code block or a scroll area is a direct child of such a box or of a
wrapper that is itself a flex item. A virtual list gets no height from a
percentage of a grown box, so it is laid over the box as an absolute child
of the box's full size. The children of a detail's stack stand in the
detail pane's scrolled area itself, so the area is their parent.

A gadget view has the height of the view's area, in every case. Its
display nodes and its inline take their own height and give way to the
height the list needs, which keeps at least one row. Only the list, when there is one, and `ts.scroll` nodes
scroll, and a code block scrolls its own lines. What does not fit is
clipped: a gadget that wants content larger than the area to scroll puts
it in a `ts.scroll` node.

Two numbers stay computed in code:

- The list window: which entries the host asks a gadget for must be known
  before render, so a virtual list takes its row count and its viewport
  height for paging. The viewport height is the height of the pane the
  list scrolls in, as the last frame laid it out. It decides which rows
  are asked for and built. The result list's page size (the whole rows of
  the window's card height minus the card's fixed parts) and a grid's
  columns and cell height (from the card's width and the split's share of
  it) are part of the window too, and so are the minimum heights that
  keep a list's pane at one row and wrapped code at three lines.
- The size of the launcher's window. GPUI cannot size a window from
  its laid-out content before layout. While a view is open the card has
  the height of the window's card and the view's area takes what the rest
  of the card leaves.

Other exceptions are on the allowlist in
`crates/torchsnap-architecture/tests/architecture/geometry.rs`, each with its
reason:

- The virtual code list's extent: its lines times the line height.
- The inline frame, which is as tall as its content up to
  `INLINE_MAX_HEIGHT`, so no ancestor of its pictures and scroll areas has
  a definite height: they are capped by that height in points.
- Overlay placement from the measured window and trigger bounds, and the
  height a select asks the popover for before its list is laid out.
- Animation progress, which layout cannot animate: the switch thumb's
  travel, the emblem's rise and the shimmer band.
- Design tokens that are sizes of their own components: the sidebar's
  space under its last item, the install review's scroll cap with the
  room of the focus ring on both sides, and the column resize handle that
  straddles the gap between two columns.
- The author's rough estimates of a view's and an inline frame's height
  in the model crate `torchsnap-gadget-ui` (`gadgets/gadget-ui`, `layout.rs`), which has no layout engine.
- A name that only looks like geometry: the room a log stack has for
  another file.
- Screenshot harnesses, which draw scenes at fixed sizes.

Reading measured bounds after layout, for hit tests, scrolling, painting
and image decode, is not geometry the rules flag; G5 bans writing a
measured value into a size or offset call.

The rule is enforced by five source rules in the architecture test,
written on `syn`:

- G1: no `fit_content(..)`.
- G2: no identifier that names a `room`.
- G3: no `+` or `-` with a `*HEIGHT` constant among its operands outside
  a `const` or `static`.
- G4: no arithmetic on a non-literal operand in the argument of a size or
  offset call (`h`, `max_w`, `mt`, `top`, ..).
- G5: no name that says `measured` or `bounds` in the argument of such a
  call.

A finding that is not on the allowlist fails the test, and an allowlist
entry that no longer matches a finding fails it too. The rules read the
sources of `torchsnap-app`, `torchsnap-ui`, the model crate
(`gadgets/gadget-ui`) and the host crate (`gadgets/gadget-ui-host`).

## Consequences

A new size computed in code fails the architecture test until it has a
reason on the allowlist. The rules read names and forms, so a value
passed through a variable escapes them: the minimum heights of the list's
pane and of wrapped code are such values, and the
ADR names them for that reason.
