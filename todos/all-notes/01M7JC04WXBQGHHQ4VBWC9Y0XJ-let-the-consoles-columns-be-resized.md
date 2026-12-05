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

## Prior art

Jakob asked (2026-11-16) whether GPUI Kit has something to borrow. `gpui-component` 0.8.1 `src/table/` (Apache-2.0; `state.rs` 3 050 lines, `column.rs`, `delegate.rs`) has drag-resizable columns, a double-click on a handle that fits the column (`TableState::fit_col`, measured through `TableDelegate::fit_column`), sorting and fixed columns. It renders rows with `uniform_list` (one height for all rows), so it cannot hold the console's wrapping rows as a whole; the column layer (header, handles, fit measurement, width state) is the part to copy, with attribution, under the rule from 2026-11-15: no Kit dependency, copy small Apache-2.0 patterns where they fit. Column widths come from measured content by default (see the timestamp todo), the drag overrides them.

## Open questions

- Which columns resize (source surely; time and level probably fixed to their content)?
- Persist per user in the settings file, or only for the window's lifetime?
- Does a header row also sort or filter (the source cell already filters on click)?

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
