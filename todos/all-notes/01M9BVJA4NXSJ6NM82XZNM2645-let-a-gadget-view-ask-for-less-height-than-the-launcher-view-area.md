---
title: "Let a gadget view ask for less height than the launcher view area"
kind: feature
component: ui
horizon: next
origin: request
tags: [ux, api-design, rendering]
---
# Let a gadget view ask for less height than the launcher view area

A gadget view in the launcher always fills the whole view area, 448 points
high, whatever it shows. Jakob wants the area to be a ceiling instead: a
gadget may take up to that height, and a view that needs less makes the
area, and with it the launcher card, shrink. He asked on 2026-12-08 (asqr
round 283) to look at this right after the 0.17.0 release. Everything was
decided on 2026-12-09 (asqr sessions 01M9DBY3HK, 01M9DC8Y1H, 01M9DDEAH7,
01M9DNRC45); the design study and renders are in the rewrite logbook on
mother, `~/playground/2026_11_25_torchsnap-rewrite-linux/design/view-height/`.

## Decisions (Jakob, 2026-12-09)

- **Rule: fit.** A view is as tall as its content, at most 448 points;
  the card follows. Content taller than that stops at 448 and scrolls in
  the kit's lists, grids and scroll views. Content outside a scroll area
  is cut off at the ceiling, as today.
- **No animation.** The card changes height from one frame to the next
  while typing, as the result list already does.
- **Full area on request.** A view whose root sets
  `min.height = Size::Fraction(1.0)` gets the full 448 (a host rule: the
  area gets a definite height when the root asks for 100 %; without it a
  percentage against a content-sized parent resolves to auto, as in
  CSS). No new API field. The Clipboard Manager uses it, which also
  removes the empty band under its list with three entries.
- **Loading placeholder: one row** (`rows-1`, the kit's
  `placeholder_rows(Single, 1)`, 56 points) instead of nine, so a view
  grows from a small card instead of shrinking from a full one. A
  one-row view does not move at all. A gadget-supplied placeholder is a
  separate todo.
- **Emoji Picker keeps 6 rows** (decided for 0.17.0); with fewer matches
  it shows fewer rows.
- **Dialogs: no rule of their own.** If a dialog is taller than a short
  view, the view gets the full 448 while the dialog is open.
- **A new ADR** amends ADR 0049 ("in every case" the area's height) and
  resolves the conflict with ADR 0035, which already says "as tall as
  its content".
- The docs and the kit pages that teach "fill the view" need new wording.
- Not asked: the settings page view and the inline view. They keep their
  rules unless the implementation shows a reason to change them.

## Prototype

Branch `view-height` (dd17bdbc9 gallery scenes of short views, 3541717a7
the ceiling behind `TORCHSNAP_VIEW_HEIGHT`, not meant for main): changes
in `windows/launcher/mod.rs`, `view_panel.rs`, a `view_height.rs`, and
`torchsnap-ui`'s `scroll_view.rs` (the scroll view's content becomes a
flex item so it scrolls at the ceiling). Branch `placeholder-variants`
holds the placeholder study (`TORCHSNAP_PLACEHOLDER`). Neither ran the
gates.

## How it was before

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
