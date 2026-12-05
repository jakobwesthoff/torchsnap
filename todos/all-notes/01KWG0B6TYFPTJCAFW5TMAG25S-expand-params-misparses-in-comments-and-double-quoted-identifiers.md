---
title: "expand_params misparses ? in comments and double-quoted identifiers"
kind: bug
component: backend
impact: low
---
# expand_params misparses ? in comments and double-quoted identifiers

`expand_params` in `crates/torchsnap-core/src/storage/sql_storage.rs` walks the SQL text to expand `SqlValue::List` parameters. It skips single-quoted literals only, so a `?` inside a comment or a double-quoted identifier is taken for a placeholder and every later parameter binds to the wrong placeholder. Only host-internal callers can reach it today, since the WIT `sql-value` has no list variant. Read in the code, not reproduced (checked 2026-11-20).

## Problem

`expand_params` treats every `?` outside a single-quoted literal as a placeholder. A `?` inside a double-quoted identifier (`"weird?col"`), a line comment (`-- what?`) or a block comment (`/* ? */`) shifts the pairing of placeholders and parameters for the rest of the statement. Doubled `''` escapes inside literals happen to work, because the walk re-enters literal mode on the second quote. The expansion only runs when a `List` parameter is present.

The mismatch no longer panics: since `0e637b68` a missing parameter returns `ParamError::TooFewParams` and a nested list `ParamError::NestedList`. A shifted pairing with enough parameters still binds silently wrong values, or ends in `TooFewParams` far from its cause.

## Impact

Host-internal only for now: wrong parameter binding, or a confusing error, for queries that combine a `List` parameter with a comment or quoted identifier containing `?`.

## Suggested fix

Extend the skip logic to `--` and `/* */` comments and to double-quoted identifiers. A regression test with `-- huh?` and `"a?b"` in the SQL and a `List` parameter pins it. Alternatively document on `SqlValue::List` that expansion assumes SQL whose only quoted text is single-quoted literals.
