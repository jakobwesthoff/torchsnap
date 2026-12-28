# 49. Let the layout engine size everything drawn inside the window

Date: 2026-11-24

## Status

Accepted

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amended by [84. Drop the geometry rule that bans the word room](0084-drop-the-geometry-rule-that-bans-the-word-room.md)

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
of the box's full size. The detail pane of the kit's list with detail is
a column that stretches the detail across its width; the gadget lays out
the detail. A detail that takes the pane's height grows with a minimum
height of 0, so a scroll area inside the detail takes the overflow and the
pane does not cut it.

A gadget view in the launcher is as tall as its content, at most the view
area of a full page of result rows. The card follows the view's height
from one frame to the next, without animation. Its display nodes and its
inline take their own height and give way to the height the list needs,
which keeps at least one row. Only the list, when there is one, and
scrolling `div`s scroll, and unwrapped code scrolls its own lines. What
does not fit is clipped at the area's bottom: a gadget that wants content
larger than the area to scroll puts it in a scrolling `div`, such as the
kit's `scroll_area`. The Emoji Picker keeps the 6 rows its grid shows in
the whole area and shows fewer when its matches fill fewer.

A view whose root `div` sets `min.height` to `Size::Fraction(1.0)` gets
the whole area. The host then gives the area a height of its own, since a
percentage against an area as tall as its content resolves to auto, as in
CSS. The tree and the gadget API have no field for it. The Clipboard
Manager's history and the Dictionary's view while it shows hits ask for
the whole area this way. While a dialog is open over the view, the view's
own overlay or the host's confirmation, the view gets the whole area.

Before a view's first tree the area shows one placeholder row of the
kit's `placeholder_rows`, so the card starts at one row and grows with the
view.

The kit's scroll view lays its content area out as a flex item of its
outer box, which starts at its content's height and grows into or shrinks
to the box, rather than as 100 % of the box's height. A percentage does
not resolve against a box that gets its height from flexing in a card
without a height of its own.

The settings page view and the inline view keep their own rules (ADR 35).

Two numbers stay computed in code:

- The list excerpt: which entries the host asks a gadget for must be known
  before render, so a virtual list takes its row count and its viewport
  height for paging. The viewport height is the height of the pane the
  list scrolls in, as the last frame laid it out. It decides which rows
  are asked for and built. The result list's page size (the whole rows of
  the window's card height minus the card's fixed parts) and a grid's
  columns and cell height (from the width of the grid's viewport in the
  last frame) are part of the excerpt too.
- The size of the launcher's window. GPUI cannot size a window from
  its laid-out content before layout. While a view takes the whole area
  the card has the height of the window's card and the view's area takes
  what the rest of the card leaves; otherwise that height is the card's
  greatest.

Other exceptions are on the allowlist in
`crates/torchsnap-architecture/tests/architecture/geometry.rs`, each with its
reason:

- Overlay placement from the measured window and trigger bounds, and the
  height a select asks the popover for before its list is laid out.
- Animation progress, which layout cannot animate: the switch thumb's
  travel and the emblem's rise.
- Design tokens that are sizes of their own components: the sidebar's
  space under its last item, the install review's scroll cap with the
  room of the focus ring on both sides, and the column resize handle that
  straddles the gap between two columns.
- A name that only looks like geometry: the room a log stack has for
  another file.

Reading measured bounds after layout, for hit tests, scrolling, painting
and image decode, is not geometry the rules flag; G5 bans writing a
measured value into a size or offset call.

The rule is enforced by four source rules in the architecture test,
written on `syn`:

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
passed through a variable escapes them.

A view that fills the area with `grow` collapses onto its content: a
spacer that pushes content to the bottom, a column that centres an empty
state and a detail whose facts stand at the bottom all end under their
content. Such a view asks for the whole area with the root's least height
of 100 %.

The card changes height while the user types into a view whose rows
follow the query, as the result list's card already does. Opening a
dialog over a view shorter than the area makes the card as tall as the
window's card until the dialog closes.
