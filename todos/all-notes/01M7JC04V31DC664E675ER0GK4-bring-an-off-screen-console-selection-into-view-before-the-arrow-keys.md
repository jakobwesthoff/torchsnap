---
title: "Bring an off-screen console selection into view before the arrow keys move it"
kind: improvement
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Bring an off-screen console selection into view before the arrow keys move it

Jakob, 2026-11-16, about the developer console: "when up down arrows are used for scrolling and the selected element is not in view, it should be moved into view first".

## Goal

When the selected record is scrolled out of view (the user scrolled with the wheel or trackpad), the first Up or Down press scrolls the selected record back into view and does not move the selection; the next press moves it as usual.

## Today

Read in the code (2026-11-16): `ConsoleWindow::select` (`console/mod.rs`) asks the model to step from the old selection (`model.select(step)`) and then calls `scroll_to_row` for the new row (`torchsnap-ui/src/scroll/virtual_list.rs`, which pauses tail following and reveals the row). So the first press after scrolling away selects the neighbour of the off-screen row and jumps there.

## Proposal

Ask the list whether the selected row is fully visible (its visible range); if not, reveal it and stop. Same for Page Up and Page Down. Tests: select a row, scroll it out of view, press Down: the selection is unchanged and the row is visible; press Down again: it moves by one. Check whether the launcher's result list or other keyboard lists need the same rule; the launcher list cannot be scrolled away from its selection today.

## Open questions

- Should Home and End keep jumping regardless (likely yes, they name a target)?

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
