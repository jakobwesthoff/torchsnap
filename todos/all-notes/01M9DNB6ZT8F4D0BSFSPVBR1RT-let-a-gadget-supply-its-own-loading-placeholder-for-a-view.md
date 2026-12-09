---
title: "Let a gadget supply its own loading placeholder for a view"
kind: feature
component: gadget-host
status: needs-discussion
origin: idea
tags: [api-design, ux]
---
# Let a gadget supply its own loading placeholder for a view

Jakob's idea of 2026-12-09 (asqr session 01M9DDEAH7, view height round
3): until a gadget's view sends its first tree, the launcher shows one
generic placeholder for every gadget. A gadget could instead hand the
host a placeholder of its own that stands ready while it builds and sends
its content, for example the Emoji Picker an empty grid of its cell size,
so the card opens in the shape the view will have. Jakob: "Das macht die
Sache wahrscheinlich wieder ziemlich kompliziert, aber die Idee fände ich
cool."

## Today

Before the first tree the launcher draws placeholder rows of its own
(`waiting_rows` in `crates/torchsnap-app/src/windows/launcher/view_panel.rs`).
The gadget is not asked: the placeholder exists exactly because the
gadget has not answered yet. With the view height rule of 2026-12-09
(content height, at most 448) the generic placeholder becomes small and
the card grows when the tree arrives.

## Open questions

- When would the host get the gadget's placeholder? It has to be there
  before the first view call answers, so it cannot come from that call:
  in the manifest (static, a kit shape such as "grid of cells of N
  points" or "list of N rows"), at gadget start, or as an earlier and
  cheaper export.
- What it may contain: a few kit shapes only (rows, grid cells, a block
  of a height) keep it small and checkable; a full UI tree would need the
  tree checks and could be as slow as the view itself.
- Whether it pays for itself: most gadgets answer within one or two
  frames, so the placeholder is visible mainly on a cold start or for a
  slow view.

## Relations

- Relates to: [Let a gadget view ask for less height than the launcher view area](01M9BVJA4NXSJ6NM82XZNM2645-let-a-gadget-view-ask-for-less-height-than-the-launcher-view-area.md), the height rule that makes the placeholder's size matter
- Relates to: [Consider a shimmer animation for placeholders](01M8EY0YFNJ6GS08CJ96FEBF6W-consider-a-shimmer-animation-for-placeholders.md)
