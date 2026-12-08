---
title: "Let a gadget view ask for less height than the launcher view area"
kind: feature
component: ui
status: needs-discussion
horizon: next
origin: request
tags: [ux, api-design, rendering]
---
# Let a gadget view ask for less height than the launcher view area

A gadget view in the launcher always fills the whole view area, 448 points
high, whatever it shows. Jakob wants the area to be a ceiling instead: a
gadget may take up to that height, and a view that needs less makes the
area, and with it the launcher card, shrink. He asked on 2026-12-08 (asqr
round 283) to look at this right after the 0.17.0 release.

## How it is today

- ADR 0049, Decision: "A gadget view has the height of the view's area, in
  every case." Its display nodes and inline take their own height and give
  way to the list.
- The card height comes from `full_page_card` in
  `crates/torchsnap-app/src/windows/launcher/mod.rs`: search row (60) plus
  notice plus 1 plus `PAGE_SIZE` (8, `windows/launcher/results.rs`) rows of
  `ResultRow::HEIGHT` (56) plus the footer (41). The view area is 8 times
  56 = 448 points.
- In 0.16 (Tauri) the same 448 was a ceiling (`max-h-[448px]` in
  `src/launcher/Launcher.tsx`), and a view was as tall as its content.

## What it changed

The Emoji Picker shows 6 rows instead of the 5 of 0.16: its grid fills the
448 points minus the 28 point caption, and the grid shows the whole rows
that fit (`grid_pitch` in `crates/torchsnap-ui/src/primitive/collection.rs`,
commit 0b44d9af4, Jakob's "fit rows, square" in asqr rounds 162 and 163):
420 / 68 = 6. 0.16 had a fixed `GRID_VISIBLE_ROWS = 5`. No ADR, todo or
CHANGELOG entry records the change from 5 to 6; it follows from the two
rules. Jakob keeps the 6 rows for 0.17.0.

## Open questions

- How a view says how tall it wants to be: its content height (as 0.16),
  an explicit height or row count in the tree, or a minimum and maximum.
- What a filling element (a grid that fits whole rows, a list, a detail
  pane) does when the view may be shorter: who decides its height then.
- Whether the card's height change is animated, and how it combines with
  the launcher's placement and the mascot.
- What ADR 0049's "in every case" becomes; this needs a new ADR that
  amends it.
- Whether the settings page view and the inline view follow the same rule.

The derivation of the 6 rows is in the rewrite logbook on mother,
`~/playground/2026_11_25_torchsnap-rewrite-linux/design/web-shots/emoji-rows.md`.
