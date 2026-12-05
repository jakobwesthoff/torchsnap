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
and aspect-ratio layout. A parent that has more content than space gives
its child `flex_1` with `min_h_0` (or an absolute `size_full` child of a
grown box, as a grown box is no definite height for a percentage height);
it does not pass a number down.

Two numbers stay computed in code:

- The list window: which entries the host asks a gadget for must be known
  before render, so a virtual list takes its row count and its viewport
  height for paging. The viewport height is read after layout and decides
  only which rows are asked for, never a size.
- The size of the launcher's window. GPUI cannot size a window from
  its laid-out content before layout.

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
