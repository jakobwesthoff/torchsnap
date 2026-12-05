---
title: "Give the console's columns fixed widths instead of a measured, draggable column layout"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, ux]
---
# Give the console's columns fixed widths instead of a measured, draggable column layout

The developer console is the only user of `torchsnap_ui::scroll::columns`, a column layout with three kinds of column (fixed, draggable, fill), a header with drag handles, a double click and a key that fit a column to its content, and widths the window measures from text in every render. Of the console's five columns one, Source, can be dragged. Fixed widths with a cut source name would remove the component, the per-render measuring and the row re-measure it triggers.

## Finding

- `crates/torchsnap-ui/src/scroll/columns.rs` (491 lines): `Resize::{Fixed, Drag, Fill}`, `ColumnSpec`, `ColumnLayout` (an entity with `fit`, `min`, `max`, `dragged`, `drag`, `settled`, `revision`), `ColumnHeader` with a drag handle after the pattern of `gpui-component`, `widest`, `ceil_to_device`, `ColumnInsets`. Tests: `columns_tests.rs` (508 lines), a story (`tests/visual/stories/columns.rs`) and 4 reference pictures per platform.
- Its one user: `crates/torchsnap-app/src/windows/console/mod.rs:175-181` builds Time, Level and Host as `Fixed`, Source as `Drag`, Message as `Fill`.
- `ConsoleWindow::measure_columns` (lines 873 to 920) runs at the top of every `render` (588). It lays out ten clock strings, every level label, every source label and five titles through the text system to find the widest, sets the fits and limits, and when the layout's revision moved it tells the list that every row may have changed height (`list.rows_changed`, which re-measures the variable rows).
- `FitSourceColumn` with its key W (`keys.rs:75, 95, 164`), `fit_source_column` (859 to 869), `applied_revision`, `MAX_SOURCE_SHARE`.
- `console/tests.rs` mentions columns 32 times.

## Why it is worth less than it costs

The console is a tool for gadget authors (ADR 84). The dragged width serves an author whose gadget id is long and who wants to see all of it in every row, or who wants more room for the message. The measuring serves "each column is exactly as wide as its content", which for Time and Level is a constant (the clock format and the level labels never change) and for Source changes when a new source logs its first record, which moves the Message column under the reader and re-measures every row.

Cost: about 1 000 lines with tests for the component, about 150 in the console, a layout pass over 20 to 40 strings per frame of a window that redraws for every new record, and the only drag interaction in the app.

## Proposal

- Time, Level and Host get widths computed once per font and scale (or constants in points for the monospace face). Source gets one fixed width, about 18 characters, and a longer name is cut with an ellipsis; the full name is already in the source select, the copied line and the row's detail.
- A row is then a plain flex row with four fixed cells and one that grows. `ColumnLayout`, `ColumnHeader`, `Resize`, `widest`, `FitSourceColumn` and `measure_columns` go; the header row is five labels with the same widths.

Smaller step: keep the Source column draggable but stop measuring per frame (measure when the set of sources changes), which keeps the component and removes the per-frame cost.

What it loses: dragging the Source column, fitting it by double click or W, and seeing a long source name in full in the row.

## Effort and risk

Small to medium. The console's visual references change slightly (column widths become constants). Check the accessibility labels the header gave the columns.

## To assess

- Has anyone used the drag? Jakob is the console's main user, so this is a direct question to him.
- Is a second window with a table planned (a gadget list with columns, a frecency table)? Then the component has a future user and stays.

Found by Fable in the review of 2026-11-29 (rendering).

## Also found by Opus

I reached the console after this todo landed and agree with the
proposal. One fact to add: no ADR decides a draggable column; the
console's ADR (84 at `HEAD`, collect flat log records only while the dev
console is enabled) covers what is collected, not how columns size.
`columns.rs` cites `gpui-component` for the drag pattern, which brings
a `THIRD-PARTY-NOTICES` entry that goes with the component.

## Lead's pre-assessment (2026-11-30)

- Verdict: decide (small question). Both reviewers agree on fixed widths.
- Question for Jakob: does he drag or fit the console's Source column? If not, fixed widths with a cut source name; if yes, the smaller step (measure only when the sources change).
