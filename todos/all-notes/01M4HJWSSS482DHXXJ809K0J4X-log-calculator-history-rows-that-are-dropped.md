---
title: "Log calculator history rows that are dropped"
kind: improvement
component: gadgets
impact: low
origin: review
tags: [error-handling, logging]
---
# Log calculator history rows that are dropped

A polish item from the post-migration validation review of 2026-04-08 (seven parallel review agents covering D1-D6 and the calculator port; items #29 and #33 there). A history row of the calculator gadget that cannot be read is dropped without a record, so the history list can silently lack entries.

## Problem

The error of `db.query(..)` is no longer swallowed: `read_history` in `gadgets/app-torchsnap-calculator/src/lib.rs` (around line 1166, which reads the history a page at a time; it was `query_history` when this todo was written) returns `Result<Vec<HistoryRow>, String>` and maps the error with `map_err`.

The remaining gap is a dropped row (checked again 2026-12-05). `HistoryRow::from_columns` (around line 1135) reads each column through `expect_text` (around line 1215), which returns `None` for a value that is not `SqlValue::Text`. The `filter_map` in `read_history` then drops that row with no record, and `load_history_row` returns `None` for it as it does for a missing row. The path is unreachable with the current schema.

## Suggested fix

Log each dropped row with the SDK's `warn!` macro, as other gadgets log through `warn!` and `error!`. The row still leaves the history, as now.

## Tests

The SDK `testing` harness runs the gadget against an in-memory SQLite database, as `a_clear_that_fails_returns_its_reason_as_a_message_and_logs_no_error` does: insert one row with a non-text column into `calc_history`, search behind `=`, assert that the history shows the other rows and one warn record names the dropped row.
