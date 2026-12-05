---
title: "Make calculator history query failures visible"
kind: improvement
component: gadgets
impact: low
origin: review
tags: [error-handling, logging]
---
# Make calculator history query failures visible

A polish item from the post-migration validation review of 2026-04-08 (seven parallel review agents covering D1-D6 and the calculator port; items #29 and #33 there). A failed history query in the calculator gadget returns an empty history with no record anywhere, so a broken history table looks like an empty one. Still so on the R3 branch (`rw-r3async`) on 2026-11-20.

## Problem

`query_history` in `gadgets/calculator/src/lib.rs` swallows the error of `db.query(..)` (`Err(_) => return vec![]`). The `filter_map` after it drops a row whose column is not `SqlValue::Text` through `expect_text`, also without a record; that path is unreachable with the current schema.

## Suggested fix

Keep the empty list as the fallback (a failed history query must not break the search) and log the failure with the SDK's `warn!` macro, as other gadgets log through `warn!` and `error!`:

```rust
let rows = match db.query(&sql_text, &params) {
    Ok(rows) => rows,
    Err(e) => {
        warn!("calculator history query failed: {e}");
        return vec![];
    }
};
```

Log a dropped row in `expect_text`'s caller the same way.

## Tests

The SDK `testing` harness runs the gadget against an in-memory SQLite database, as `a_clear_that_fails_returns_its_reason_as_a_message_and_logs_no_error` does: drop `calc_history`, search behind `=`, assert an empty answer and one warn record naming the history query.

The comment above `mod tests` says the storage and settings tests wait for an integration test fixture that is "still pending". It is stale since the harness came with step R1, and the module now holds storage and settings tests. Correct it in the same change.
