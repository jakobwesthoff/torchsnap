---
title: "Tell a gadget when SQLite rolled back its transaction and refuse writes until it ends it"
kind: improvement
component: backend
origin: discussion
tags: [capabilities]
---
# Tell a gadget when SQLite rolled back its transaction and refuse writes until it ends it

A write past a gadget database's size bound fails with `Full`, and for some statements SQLite then rolls back the whole open transaction by itself (a single-row insert does, a many-row insert fails alone; tests in `crates/torchsnap-storage/src/guest_sql/size/tests.rs`, `a_single_row_write_past_the_bound_ends_the_gadget_s_transaction` and its neighbours). The gadget learns that only from its `COMMIT`, which fails with "cannot commit - no transaction is active". Worse, every write it sends between the failed one and the `COMMIT` runs in autocommit mode and lands in the database at once, so the database ends up half written. Jakob decided on 2026-12-08 (asqr round 272) to fix this rather than only document "check every `COMMIT`" (torchsnap-docs `development/interfaces/imports.mdx`, the callout "A full database can end your transaction").

## Today

`crates/torchsnap-storage/src/guest_sql/mod.rs`, `GuestSql::run`: after every job the worker checks `conn.is_autocommit()` and, if SQLite ended the transaction, clears `shared.transaction` (the id of a transaction begun through `db.begin`). Nothing else uses that knowledge. A transaction the gadget began with its own `BEGIN` statement is not tracked at all.

## Intent

- When a statement fails and the connection was in a transaction before it and is in autocommit after it, the host remembers that the gadget's transaction was rolled back, for both forms (`db.begin` and a `BEGIN` statement).
- The failing statement's error says so, for example "... and SQLite rolled the transaction back".
- Until the gadget ends the transaction (`ROLLBACK` or `COMMIT` as a statement, `rollback`/`commit` on the `db.begin` handle, or dropping the handle), every further statement fails with an error that says the transaction was rolled back and must be ended first. `ROLLBACK` then succeeds and clears the state; `COMMIT` fails with that same explanation and clears it too.
- Gadget code that passes errors on with `?` stops at the first failure and never writes outside its transaction.

## Open points

- Whether the error can stay a message on an existing error kind, so the gadget API (WIT) does not change. Check `GuestSqlError`, the WIT `sql` error type and `gadgets/released-api/` before deciding; if the WIT has to change, stop and ask.
- Other failures that end a transaction the same way (an interrupt at the time limit, `SQLITE_NOMEM`, `SQLITE_IOERR`) get the same treatment if they pass through the same path.

## Done when

Tests in `torchsnap-storage` cover both transaction forms: the failing write's error, the refused follow-up statements, `ROLLBACK` and `COMMIT` afterwards, a statement after that runs normally, and a many-row write that fails alone keeps its transaction. The docs callout in torchsnap-docs `next` is updated to the new behaviour, and a CHANGELOG entry is written.
