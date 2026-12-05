---
title: "Fit the launcher card and result list to small displays"
kind: improvement
component: ui
status: blocked
origin: discussion
tags: [ux]
---
# Fit the launcher card and result list to small displays

The GPUI launcher fits its card and its result list to the work area. What is left is the same fit for gadget views (inline and full), which the GPUI launcher does not show yet: it answers a gadget view with the "view is not available" footer (ADR 0078). This waits on the gadget UI design.

## Decisions

- 2026-10-24: keep the fixed-size window on Linux (no maximized window) and adapt the page instead.
- 2026-10-24: when not all rows fit, cap the list to the room there is and let the rest scroll, on all platforms. This holds for gadget views as well, such as the emoji grid. Rejected: showing fewer results with no way to reach the others.
- 2026-10-24: not now. The maintainer: it "hört sich nämlich gar nicht so unkompliziert an, weil es auch Gadgets und die Art, wie die Rendern und so weiter betrifft, da müssen wir uns definitiv über die API Gedanken machen und wie wir diese Informationen, die da zur Verfügung steht, überhaupt in die UI transportieren und dann auch zu den Gadget-Renderern wie Emoji und so weiter."
- 2026-11-16: the GPUI launcher does this for the result list: `placement.rs` clamps the card to the work area (16 pt bottom margin, headroom above), `rows_that_fit` lowers the visible rows from 8 to what fits (at least 1), the rest scrolls, page keys move by the visible rows. Still open: gadget views (inline and full), which assumed the full 448 px of the old launcher.

## Open questions

- What do gadget views get from the GPUI launcher: a maximum height through the view API, or only a scrolling container around them? The old emoji grid assumed 448 px (449 px with its search bar, measured on GNOME, 2026-10-24), before the launcher changes above.
- How does keyboard selection keep the selected cell or row visible when a view scrolls?

These are questions of the gadget UI design.

## Tests to plan

Once gadget views exist in the GPUI launcher: a full gadget view and an inline view above a capped list under each room size the cap can hit (full 8 rows, a partial row, less than the empty card), and keyboard selection scrolling the selected row or grid cell into view. The result list itself is covered by the placement and `rows_that_fit` tests of the GPUI launcher.

## Relations

- Depends on: [Decide how gadgets provide UI without a WebView](01M7G96Y9FAEZ0CXSZ261GQ37P-decide-how-gadgets-provide-ui-without-a-webview.md)
- Blocked by: the gadget view UI design (the GPUI launcher shows no gadget views yet, ADR 0078)
