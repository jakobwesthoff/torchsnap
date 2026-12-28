---
title: "Fit the launcher card and result list to small displays"
kind: improvement
component: ui
origin: discussion
tags: [ux]
---
# Fit the launcher card and result list to small displays

The GPUI launcher fits its card and its result list to the work area. What is left is the same fit for gadget-drawn content: the inline view above the results and launcher views (rows, grid, detail).

## Decisions

- 2026-10-24: keep the fixed-size window on Linux (no maximized window) and adapt the page instead.
- 2026-10-24: when not all rows fit, cap the list to the room there is and let the rest scroll, on all platforms. This holds for gadget views as well, such as the emoji grid. Rejected: showing fewer results with no way to reach the others.
- 2026-10-24: not now. The maintainer: it "hört sich nämlich gar nicht so unkompliziert an, weil es auch Gadgets und die Art, wie die Rendern und so weiter betrifft, da müssen wir uns definitiv über die API Gedanken machen und wie wir diese Informationen, die da zur Verfügung steht, überhaupt in die UI transportieren und dann auch zu den Gadget-Renderern wie Emoji und so weiter."
- 2026-11-16: the GPUI launcher does this for the result list: `crates/torchsnap-app/src/windows/launcher/placement.rs` clamps the card to the work area (`BOTTOM_MARGIN` of 16 pt, headroom above, the room is `max_card_height`), `fit_to_work_height` (`crates/torchsnap-app/src/windows/launcher/mod.rs`) with `rows_in` (`results.rs` in the same folder) lowers the visible rows from 8 to what fits (at least 1), the rest scrolls, page keys move by the visible rows.
- 2026-11-20, maintainer (gadget UI design, Q9): the launcher's content room stays 448 points.

## How the gadget UI design answers the earlier questions

The gadget UI architecture document attached to the todo "Finish the declarative gadget API and gadget UI rebuild" settles what was open here:

- A gadget gets no height through the API. The room is at most 8 rows of 56 points, 448 points, "less on a small work area" (section 4.5). Without a `split` the room scrolls as one and the host keeps the selected stop visible while the user moves through it; with a `split` the list pane scrolls on its own (4.5).
- The inline view takes its height from its content, 56 to 140 points, and the result list takes the rest of the room in whole rows, at least one (3.2).
- The emoji grid fits its columns to the width and moves by cell rows (4.3, step U5).

Checked on 2026-12-05. The inline view takes its room from the same cap: `page_rows` in `crates/torchsnap-app/src/windows/launcher/mod.rs` subtracts the measured inline height from the card height that `fit_to_work_height` fixes, keeps at least one row, and `inline_tests.rs` covers it (`page_keys_walk_the_rows_beside_the_view_on_a_short_work_area`, `a_page_of_one_row_moves_one_row_from_the_view_and_back`). An open launcher view fills the height the card leaves (`view_panel.rs`), so its room follows the cap too.

What remains is the check and the tests for the full launcher view (rows, grid, detail) and the emoji grid (a virtual grid, `crates/torchsnap-ui/src/primitive/virtual_grid.rs`): that they scroll inside the room the cap leaves and keep the selected cell in view. No test in `view_session_tests/` runs under a short work area (no call of `fit_to_work_height`).

## Tests to plan

A full launcher view and the emoji grid, each under the room sizes the cap can hit (full 8 rows, a partial row, less than the empty card), and keyboard selection scrolling the selected row or grid cell into view. The result list is covered by the placement tests in `crates/torchsnap-app/src/windows/launcher/placement_tests.rs` and the launcher tests such as `a_roomy_work_area_keeps_eight_rows` (`crates/torchsnap-app/src/windows/launcher/tests.rs`), the inline view by `inline_tests.rs`.
