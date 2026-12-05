---
title: "Let the console's columns be resized"
kind: feature
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Let the console's columns be resized

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). Jakob: "why isnt the table resizable". The console list has fixed columns: time 84 px, level 44 px, source 96 px (ellipsis), host tag 32 px, the message takes the rest (`record_row` in `console/rows.rs`). The Tauri console had fixed columns as well (85, 52 and 120 px in `LogItemRow.tsx`), so this is new, not a regression.

## Proposal

A header row above the list with the column names and drag handles between them; dragging changes the column's width for every row (the virtual list re-lays rows when widths change, `restore_estimates` in `torchsnap-ui/src/scroll/virtual_list.rs` handles the height reset). Widths persist in the settings (`devConsole.columns` or similar) and have minimums; a double click on a handle fits the column to its content. Keep the time column at least as wide as the clock string (see the timestamp todo).

## Open questions

- Which columns resize (source surely; time and level probably fixed to their content)?
- Persist per user in the settings file, or only for the window's lifetime?
- Does a header row also sort or filter (the source cell already filters on click)?

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
