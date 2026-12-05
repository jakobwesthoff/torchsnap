# 132. Let the layout engine size everything drawn inside the window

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
and aspect-ratio layout. A box that must not be taller than its parent
takes a percentage maximum height of a parent whose height the layout
fixes: a grown flex item, or a box with a height of its own. A box that
fills a grown box is laid over it as an absolute child of the box's full
size, as a grown box is no definite height for a percentage height. The
children of a detail's stack stand in the detail pane's scrolled area
itself, so the area is their parent.

A gadget view has the height of the view's area, in every case. Its
display nodes and its inline keep their own height; a picture, a code
block or a scroll node gives way to the height the list needs, which keeps
at least one row. Only the list, when there is one, and `ts.scroll` nodes
scroll. What does not fit is clipped: a gadget that wants content larger
than the area to scroll puts it in a `ts.scroll` node.

Two numbers stay computed in code:

- The list window: which entries the host asks a gadget for must be known
  before render, so a virtual list takes its row count and its viewport
  height for paging. The viewport height is the height its area was laid
  out at, read after layout. It decides which rows are asked for and
  built. The result list's page size, the whole rows of the
  window's card height minus the card's fixed parts, and a grid's columns
  and cell height, from the card's width and the split's share of it, are
  part of the window too.
- The size of the launcher's window. GPUI cannot size a window from
  its laid-out content before layout. While a view is open the card has
  the height of the window's card and the view's area takes what the rest
  of the card leaves.

Other exceptions are listed in `crates/torchsnap-app/tests/architecture/geometry.rs`,
each with its reason:

- Reads of measured bounds after layout, for hit tests, scrolling,
  painting and image decode.
- Text measurement for the column widths a virtual list needs.
- Design tokens, which are the sizes of their own components.
- Animation progress, which layout cannot animate.
- The room of a focus ring around a scroll area.
- Overlay placement from the measured window and trigger bounds.
- Screenshot harnesses, which draw scenes at fixed sizes.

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
entry that no longer matches a finding fails it too. An entry that waits
for a fix names the review's violation (V1 to V18) it waits for.

## Consequences

A new size computed in code fails the architecture test until it has a
reason on the allowlist. The rules read names and forms, so a value
passed through a variable escapes them.
