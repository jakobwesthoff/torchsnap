# 127. Make a launcher view as tall as its content unless its root asks for the whole area

Date: 2026-11-24

## Status

Accepted

## Context

The launcher shows its results as a list, and the card around it is only as
tall as the list needs. A gadget can show a view in place of the results, a
tree of elements that the launcher draws (ADR 83). A view can be small, like
the calculator with a single result. It can also need all the space there
is, like the clipboard history with the detail of an entry beside its list.

The launcher doesn't know which kind it has in front of it. So there has to
be a rule for the height of a view, and a way for a gadget to ask for
another one.

## Decision

**A view in the launcher is as tall as its content.** It can grow up to the
height of a full page of result rows, which is the whole area. The card
follows the height of the view at once, without an animation.

**What doesn't fit is cut off at the bottom.** Only lists, grids and `div`s
that are set to scroll do scroll. A gadget whose content can be taller than
the area puts it into such a `div`, for example with the SDK's component
`scroll_area`.

**A view gets the whole area when its root asks for it.** The root is the
outermost element of the tree. When it is a `div` with a minimum height of
100 %, the launcher gives the view the whole area. There is no separate
field for this in the tree or in the gadget API. The SDK's component
`whole_view_area` builds such a root. The clipboard history uses this, and
so does the dictionary while it shows hits.

The launcher has to look for this minimum height itself. In CSS, a
percentage of a parent that is only as tall as its content has no effect. So
the launcher gives the area a fixed height in this case.

**A dialog gets the whole area too.** While a dialog of the view or a
confirmation is open over a view, the card is as tall as it can be. A
confirmation over the result list leaves the card as it is.

**Before the first tree the view is one row high.** The launcher shows a
single placeholder row until the gadget has sent its tree, and the card
grows from there.

## Consequences

- The card changes its height while the user types, when the number of rows
  in the view follows the search text. The result list does the same.
- The card jumps to its full height when a dialog opens over a small view,
  and back when it closes.
- Content that is meant to fill the area collapses in a view without the
  whole area. A spacer that pushes something to the bottom, or a column that
  centres a text, needs a root that asks for the whole area.
