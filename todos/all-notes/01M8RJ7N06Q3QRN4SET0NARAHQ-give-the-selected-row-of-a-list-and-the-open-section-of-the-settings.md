---
title: "Give the selected row of a list and the open section of the settings sidebar more contrast in dark mode"
kind: improvement
component: ui
horizon: next
origin: discussion
tags: [ux, accessibility, gpui-rewrite]
---
# Give the selected row of a list and the open section of the settings sidebar more contrast in dark mode

Jakob, 2026-12-01, while using the rewrite on the Mac: the background of the selected row in selection lists (the launcher's results, a gadget's lists) may not stand out enough from the window in dark mode, and the same holds for the open section in the settings window's sidebar on the left (Jakob, the same day). To be discussed again, with pictures, before anything changes.

## Today

`crates/torchsnap-ui/src/theme/colors.rs` (read 2026-12-01):

- `selection`: neutral 4 in dark (`#2a2a2a`, measured on the Mac in round 48b), accent 3 in light. The module doc gives the reason for grey in dark: the orange step turns brown on a dark surface.
- The window behind it: `surface` is step 1 in light and one step higher in dark (neutral 2, `#191919`).
- `row_hover`: neutral 3, one step below the dark selection, so a hovered row is not taken for the selected one (ADR 0108).
- The settings sidebar uses its own roles, painted over `surface_subtle` (step 2 in light, one step higher in dark: neutral 3): `sidebar_selection` neutral 5 in dark (accent 4 in light), `sidebar_hover` neutral 4. So the open section sits two steps above the sidebar and one above a hovered section.
- A selected row also has the 3 pt accent bar at its leading edge and its badges switch to fill step 4 (round 86).

So in dark the selected row sits two neutral steps above the surface and one above a hovered row.

## To discuss

- Pictures of the launcher, a gadget list and the settings window in dark with the selection at today's step and one and two steps higher (rows: neutral 4, 5, 6; sidebar: neutral 5, 6, 7), and with an accent step tinted towards grey, so Jakob can judge on the Mac.
- `row_hover` and `sidebar_hover` move with them (it must stay between surface and selection), and the contrast tests of `colors_tests.rs` and the 3:1 rules for non-text elements are rechecked.
- Whether light needs the same look again (accent 3 on step 1).

## Decisions

- Jakob, 2026-12-01 (chat): talk about it again; file it and put it in the queue. The same for the open section of the settings sidebar.
- Jakob, 2026-12-01 (asqr round 108): neutral 6 is "not bad", but he wanted the tinted accent at several lightness levels and other colours first; the sidebar and the gadget lists follow whatever the rows get ("wird dann alles gleich").
- Jakob, 2026-12-01 (asqr rounds 113 and 114, after 20 variants and the whole launcher for eight of them; pictures in the Linux logbook `design/dark-selection/round2/`): **warm grey**, neutral 6 with accent 6 at 20 % over it, `neutral(6).blend(accent(6).opacity(0.2))` = `#433931`, contrast 1.56 against the surface `#191919` (today 1.23).

## What to build

- Dark theme only (`crates/torchsnap-ui/src/theme/colors.rs`): `selection` and `sidebar_selection` become the warm grey above. `row_hover` stays neutral 3 and `sidebar_hover` stays neutral 4, so a hovered row stays between the surface and the selection.
- The tests that pin the old values (`the_selection_is_orange_in_light_and_grey_in_dark`, the sidebar pins of 1.223 and 1.108 in `colors_tests.rs`) take the new values; the text-contrast tests must stay green (they did for this variant in the picture run). The module doc's reason for grey in dark gets the new reason.
- Update the Linux references of the dark scenes that show a selection; macOS ones stay until the next Mac run.
- A CHANGELOG entry under `### Changed`.
