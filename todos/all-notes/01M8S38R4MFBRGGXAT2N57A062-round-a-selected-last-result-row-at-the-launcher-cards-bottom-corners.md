---
title: "Round a selected last result row at the launcher card's bottom corners"
kind: bug
component: ui
impact: low
origin: review
tags: [rendering, gpui-rewrite]
---
# Round a selected last result row at the launcher card's bottom corners

The rule that rounds a rounded box's first and last child (todo below, ADR 0114 once built) lives in the `div` renderer and so covers only gadget trees. The launcher `Card` (`crates/torchsnap-ui/src/layout/card.rs`, radius 2xl = 16 pt, clips with `overflow_hidden`) is a plain GPUI element outside the renderer, and its children get no rounded corners. A selected result row that stands last in the card could therefore show its selection fill and its 2 pt accent bar square past the card's bottom corners, as the group did before the rule.

## When it can show (inferred from the code on 2026-12-01, not seen in the app)

- The search row is the card's first child (`crates/torchsnap-app/src/windows/launcher/mod.rs`, around line 1616), so no result row reaches the top corners.
- In the results panel the footer comes last (`results_panel.rs`, around lines 78-99). It is left out only when the selected entry has no primary action and no hints (`slots.rs` around 118-121, `launcher/mod.rs` around 1406-1413). Only then does a selected last result row reach the bottom corners.
- A gadget view always has a footer (`view_panel.rs`, around 141-156). The welcome window's preview card selects its first row, right under the search row (`welcome/preview.rs`).

## To do

First check in the app or a launcher scene whether such an entry exists and the defect shows. If it does, give the last result row the card's inner radius (16 minus the card's border width) at its bottom corners while no footer follows it, in the launcher's own layout code.

## Decisions

- 2026-12-01, Jakob, asqr round 130: file it with low impact, so the gap is not forgotten.

## Relations

- Relates to: [Clip the selection bar of a row at the rounded corners of its group](01M8RP3EGGN3NF6SK44ARQNSAA-clip-the-selection-bar-of-a-row-at-the-rounded-corners-of-its-group.md)
