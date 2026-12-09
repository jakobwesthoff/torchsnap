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

Before the first tree the launcher draws one placeholder row of its own
(`waiting_row` in `crates/torchsnap-app/src/windows/launcher/view_panel.rs`).
The gadget is not asked: the placeholder exists exactly because the
gadget has not answered yet. A launcher view is as tall as its content,
at most 448 points (ADR 0071), so the card starts at that one row and
grows when the tree arrives; this is why the placeholder's size matters.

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

- Relates to: [Consider a shimmer animation for placeholders](01M8EY0YFNJ6GS08CJ96FEBF6W-consider-a-shimmer-animation-for-placeholders.md)
