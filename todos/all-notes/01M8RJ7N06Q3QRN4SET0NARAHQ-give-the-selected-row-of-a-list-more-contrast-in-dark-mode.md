---
title: "Give the selected row of a list more contrast in dark mode"
kind: improvement
component: ui
status: needs-discussion
horizon: next
origin: discussion
tags: [ux, accessibility, gpui-rewrite]
---
# Give the selected row of a list more contrast in dark mode

Jakob, 2026-12-01, while using the rewrite on the Mac: the background of the selected row in selection lists (the launcher's results, a gadget's lists) may not stand out enough from the window in dark mode. To be discussed again, with pictures, before anything changes.

## Today

`crates/torchsnap-ui/src/theme/colors.rs` (read 2026-12-01):

- `selection`: neutral 4 in dark (`#2a2a2a`, measured on the Mac in round 48b), accent 3 in light. The module doc gives the reason for grey in dark: the orange step turns brown on a dark surface.
- The window behind it: `surface` is step 1 in light and one step higher in dark (neutral 2, `#191919`).
- `row_hover`: neutral 3, one step below the dark selection, so a hovered row is not taken for the selected one (ADR 0108).
- The sidebar uses its own roles: `sidebar_selection` neutral 5 in dark, `sidebar_hover` neutral 4.
- A selected row also has the 3 pt accent bar at its leading edge and its badges switch to fill step 4 (round 86).

So in dark the selected row sits two neutral steps above the surface and one above a hovered row.

## To discuss

- Pictures of the launcher and a gadget list in dark with the selection at neutral 4 (today), 5 and 6, and with an accent step tinted towards grey, so Jakob can judge on the Mac.
- `row_hover` moves with it (it must stay between surface and selection), and the contrast tests of `colors_tests.rs` and the 3:1 rules for non-text elements are rechecked.
- Whether light needs the same look again (accent 3 on step 1).

## Decisions

- Jakob, 2026-12-01 (chat): talk about it again; file it and put it in the queue.
