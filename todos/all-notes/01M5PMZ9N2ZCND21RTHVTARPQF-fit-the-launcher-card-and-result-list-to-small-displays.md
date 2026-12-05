---
title: "Fit the launcher card and result list to small displays"
kind: improvement
component: ui
status: blocked
origin: discussion
tags: [ux]
---
# Fit the launcher card and result list to small displays

The GPUI launcher fits its card and its result list to the work area. What is left is the same fit for gadget-drawn content: the inline view above the results and launcher views (rows, grid, detail), which the GPUI launcher does not show yet (it answers a view with the "view is not available" footer, ADR 0078). The steps of the gadget rebuild that build them are the todos this one depends on.

## Decisions

- 2026-10-24: keep the fixed-size window on Linux (no maximized window) and adapt the page instead.
- 2026-10-24: when not all rows fit, cap the list to the room there is and let the rest scroll, on all platforms. This holds for gadget views as well, such as the emoji grid. Rejected: showing fewer results with no way to reach the others.
- 2026-10-24: not now. The maintainer: it "hört sich nämlich gar nicht so unkompliziert an, weil es auch Gadgets und die Art, wie die Rendern und so weiter betrifft, da müssen wir uns definitiv über die API Gedanken machen und wie wir diese Informationen, die da zur Verfügung steht, überhaupt in die UI transportieren und dann auch zu den Gadget-Renderern wie Emoji und so weiter."
- 2026-11-16: the GPUI launcher does this for the result list: `crates/torchsnap-app/src/windows/launcher/placement.rs` clamps the card to the work area (`BOTTOM_MARGIN` of 16 pt, headroom above), `rows_that_fit` lowers the visible rows from 8 to what fits (at least 1), the rest scrolls, page keys move by the visible rows.
- 2026-11-20, maintainer (gadget UI design, Q9): the launcher's content room stays 448 points.

## How the gadget UI design answers the earlier questions

The architecture in the GPUI rewrite logbook (`plans/gadget-ui2/architecture.md`) settles what was open here:

- A gadget gets no height through the API. The room is at most 8 rows of 56 points, 448 points, "less on a small work area" (section 4.5). Without a `split` the room scrolls as one and the host keeps the selected stop visible while the user moves through it; with a `split` the list pane scrolls on its own (4.5).
- The inline view takes its height from its content, 56 to 140 points, and the result list takes the rest of the room in whole rows, at least one (3.2).
- The emoji grid fits its columns to the width and moves by cell rows (4.3, step U5).

What remains for this todo is to check that each of those steps takes its room from the same cap as the result list (`rows_that_fit` and the room `placement.rs` computes), not from the fixed 448 points.

## Tests to plan

Once the steps have landed: an inline view above a capped list, a full launcher view and the emoji grid, each under the room sizes the cap can hit (full 8 rows, a partial row, less than the empty card), and keyboard selection scrolling the selected row or grid cell into view. The result list itself is covered by the placement and `rows_that_fit` tests of the GPUI launcher.

## Relations

- Depends on: [Show a gadget-drawn inline view above the results and give the calculator its answer back](01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md)
- Depends on: [Add launcher views with lists driven by gadget sessions](01M7V7QKZ85R1RE17W56QA63AQ-add-launcher-views-with-lists-driven-by-gadget-sessions.md)
- Depends on: [Add large collections, the grid and the detail pane to launcher views](01M7V7S7GEAMJ0HYW73H71H8DN-add-large-collections-the-grid-and-the-detail-pane-to-launcher-views.md)
