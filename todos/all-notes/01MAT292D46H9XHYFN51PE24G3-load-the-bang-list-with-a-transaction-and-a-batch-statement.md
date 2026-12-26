---
title: "Load the bang list with a transaction and a batch statement"
kind: refactor
component: gadgets
origin: review
tags: [cleanup, simplification]
---
# Load the bang list with a transaction and a batch statement

Two reviewers of the cleanup review of 2026-12-26 found independently that the Bangs gadget still manages its import transaction by hand, although the SDK has offered `begin` and `execute_batch` since ADR 0059. Read in the code, not tried. Changes only the gadget: no WIT, no SDK.

## What is there now

`gadgets/app-torchsnap-bangs/src/lib.rs`, `import_bangs`:

- It runs `BEGIN` as a statement, then the work in a closure, then `COMMIT` or `ROLLBACK` as statements.
- It inserts about 13,000 bangs with one `db.execute` each, so one host call per bang.
- The comment above it says that the WIT `sql` interface has no transaction. That has been false since ADR 0059, whose context names this import as a reason for the feature.

The query parsing in the same file takes a detour. `find_bang_token` finds a token by its index, turns the index into a byte offset with `byte_offset_of_token`, and `remove_bang_token` cuts at that offset and then splits the rest on whitespace again.

## Target

```rust
let tx = db.begin(BeginMode::Immediate)?;
tx.execute("DELETE FROM bangs", &[])?;
tx.execute("DELETE FROM metadata", &[])?;
tx.execute_batch(INSERT_BANG, &rows)?;
// the metadata rows and the two counts
tx.commit()?;
```

(The error texts are left out here.) A `?` drops the transaction and the host rolls it back, so the closure and the manual bracket go.

For the tokens, `find_bang_token` returns the trigger and the token's index, and the rest of the query is the other tokens joined with a space. `byte_offset_of_token` goes.

## Watch out

- The error text names the bang today (``insert bang `g` ``). `BatchError::row` is the index into the batch, so `entries[row].t` gives the same text.
- `count_rows` takes a `&SqlHandle`. Statements on the handle run inside the open transaction, so it can stay as it is.
- Keep `INSERT OR IGNORE`. The batch rule in `gadgets/gadget-sql/src/batch.rs` looks at the first word and accepts it.
- The import now holds all rows as `SqlValue`s at once. Check that the start of the gadget stays within its memory bound (ADR 0045).

## Tests

- The import tests in `gadgets/app-torchsnap-bangs/src/tests.rs` hold the result. None makes a statement fail, so add one first: with `Fakes::fail_sql_after`, a failing import keeps the rows of the earlier one.
- The tests of `find_bang_token` assert byte offsets and need the token index instead. The tests of `byte_offset_of_token` go. Those of `remove_bang_token` keep their expected strings.

## Done when

`rg '"BEGIN"|"COMMIT"|"ROLLBACK"' gadgets/app-torchsnap-bangs` finds nothing, and the comments about the missing transaction and about code "ported verbatim from the native gadget" are gone.

## Against it

The code works, and the import runs only when the bundled list changed.

Effort: small.
