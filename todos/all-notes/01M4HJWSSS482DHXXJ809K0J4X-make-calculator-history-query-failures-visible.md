---
title: "Make calculator history query failures visible"
kind: improvement
component: gadgets
impact: low
origin: review
tags: [error-handling, logging]
---
# Make calculator history query failures visible

A polish item from the post-migration validation review of 2026-04-08 (seven parallel review agents covering D1-D6 and the calculator port; items #29 and #33 there). A history row of the calculator gadget that cannot be read is dropped without a record, so the history list can silently lack entries.

## Problem

The error of `db.query(..)` is no longer swallowed: `query_history` in `gadgets/calculator/src/lib.rs` (around line 914) now returns `Result<Vec<HistoryRow>, String>` and maps the error with `map_err`.

The remaining gap is a dropped row. `HistoryRow::from_columns` (around line 892) reads each column through `expect_text` (around line 953), which returns `None` for a value that is not `SqlValue::Text`. The `filter_map` in `query_history` then drops that row with no record. The path is unreachable with the current schema.

## Suggested fix

Log each dropped row with the SDK's `warn!` macro, as other gadgets log through `warn!` and `error!`. The row still leaves the history, as now.

## Tests

The SDK `testing` harness runs the gadget against an in-memory SQLite database, as `a_clear_that_fails_returns_its_reason_as_a_message_and_logs_no_error` does: insert one row with a non-text column into `calc_history`, search behind `=`, assert that the history shows the other rows and one warn record names the dropped row.

The comment above `mod tests` (around lines 964-966) says the storage and settings tests wait for an integration test fixture that is "still pending". That comment is still present. It is stale since the harness came with step R1, and the module now holds storage and settings tests. Correct it in the same change.
