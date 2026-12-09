# 71. Make a launcher view as tall as its content, at most the view area

Date: 2026-12-09

## Status

Accepted

Amends [35. Build gadget UI from layout primitives shared by host and SDK and show one inline view above the results](0035-build-gadget-ui-from-layout-primitives-shared-by-host-and-sdk-and-show-one-inline-view-above-the-results.md)

Amends [49. Let the layout engine size everything drawn inside the window](0049-let-the-layout-engine-size-everything-drawn-inside-the-window.md)

## Context

ADR 35 says a view is as high as its content, at most the area. ADR 49
says a gadget view has the height of the view's area in every case, and
that the card has the height of the window's card while a view is open.
The code followed ADR 49: every launcher view had an area of 448 points,
the `PAGE_SIZE` of 8 result rows of 56 points, and a view shorter than
that left the rest of the area empty. Before a view's first tree, nine
placeholder rows filled the area. The launcher of 0.16 had the 448 points
as a greatest height, and a view was as tall as its content.

## Decision

A gadget view in the launcher is as tall as its content, at most the view
area of a full page of result rows. The card follows the view's height
from one frame to the next, without animation. Content taller than the
area stops at it: the kit's lists, grids and scroll views scroll the rest,
and content outside a scroll area is clipped at the area's bottom. The
Emoji Picker keeps the 6 rows its grid shows in the whole area and shows
fewer when its matches fill fewer.

A view whose root `div` sets `min.height` to `Size::Fraction(1.0)` gets
the whole area. The host then gives the area a height of its own, since a
percentage against an area as tall as its content resolves to auto, as in
CSS. The tree and the gadget API gain no field for it. The Clipboard
Manager's history and the Dictionary's view while it shows hits ask for
the whole area this way.

While a dialog is open over the view, the view's own overlay or the host's
confirmation, the view gets the whole area.

Before a view's first tree the area shows one placeholder row of the
kit's `placeholder_rows`, so the card starts at one row and grows with the
view.

The kit's scroll view lays its content area out as a flex item of its
outer box, which starts at its content's height and grows into or shrinks
to the box, rather than as 100 % of the box's height. A percentage does
not resolve against a box that gets its height from flexing in a card
without a height of its own.

This amends ADR 49: "A gadget view has the height of the view's area, in
every case" becomes the rule above, and the card has the height of the
window's card only while the view takes the whole area; otherwise that
height is the card's greatest. It settles ADR 35's "A view is as high as
its content, at most the area", which stays. The settings page view and
the inline view keep their rules.

## Consequences

A view that fills the area with `grow` collapses onto its content: a
spacer that pushes content to the bottom, a column that centres an empty
state and a detail whose facts stand at the bottom all end under their
content. Such a view asks for the whole area with the root's least height
of 100 %.

The card changes height while the user types into a view whose rows
follow the query, as the result list's card already does. Opening a
dialog over a view shorter than the area makes the card as tall as the
window's card until the dialog closes.
