# 70. Refuse a gadget's calls after SQLite rolled back its transaction until the gadget ends it

Date: 2026-12-08

## Status

Accepted

Amends [67. Give gadgets batch statements, transactions and file readers](0067-give-gadgets-batch-statements-transactions-and-file-readers.md)

## Context

After some failures SQLite rolls back the whole transaction the failing
statement ran in. A single-row write past a gadget database's size bound is
one; a many-row write into a table with a constraint keeps a statement
journal and fails alone. The gadget learned of the rollback only from its
`COMMIT`, which failed with "cannot commit - no transaction is active". Every
write it sent between the failing one and the `COMMIT` ran in autocommit mode
and landed in the database at once, so the database ended up half written.
The maintainer decided on 2026-12-08 to fix this rather than only document
that a gadget must check every `COMMIT`.

## Decision

- The host notes a rollback by SQLite when a call of the gadget fails, the
  connection was in a transaction before the call and is not after it, and
  the call was not one that ends a transaction: a `COMMIT`, `END`,
  `ROLLBACK` or `RELEASE` statement, the transaction resource's `commit` or
  `rollback`, or the host's own rollback. This covers a transaction begun
  through `begin` and one begun with a `BEGIN` or `SAVEPOINT` statement, and
  every failure that ends a transaction this way, an interrupt at the call's
  time limit included.
- The failing statement's error carries "the statement failed and SQLite
  rolled the transaction back" in its text, after the name of the call.
- Every case of `sql-error` carries a text. Up to gadget API 0.13 `full`,
  `too-large` and `busy` carried none, so the note of a full write could
  not reach the gadget. Gadget API 0.14 gives each of them a string like
  the other cases, with the call's name and SQLite's or the host's words,
  so the note and SQLite's text reach the gadget in every case. As a WIT
  change before 1.0, it takes the next minor of both packages and of the
  SDK (ADR 0026). The maintainer decided
  on 2026-12-08 to change the WIT, as Torchsnap is before 0.17.0 and has
  no gadget authors outside the project.
- Until the gadget ends the transaction, every call fails with
  `invalid-statement`: statements, queries, batches, `begin` and `vacuum`. A
  query is refused too, as it would read the database without the
  transaction's writes while the gadget takes them for still there. The text
  says that SQLite rolled the transaction back when an earlier statement
  failed, and to end it with `ROLLBACK` or, for a resource, with its
  rollback.
- A transaction begun with a statement ends with a `ROLLBACK` statement,
  alone or as `ROLLBACK TRANSACTION`, which succeeds without reaching
  SQLite. A `COMMIT` or `END` statement fails with "nothing was committed:
  SQLite rolled the transaction back when an earlier statement failed" and
  ends it as well. `ROLLBACK TO` and `RELEASE` are refused, as they end only
  a savepoint when the transaction goes on.
- A transaction resource ends with its `rollback`, which succeeds, its
  `commit`, which fails with the same text as a `COMMIT` statement, or its
  drop. A `ROLLBACK` statement does not end it, as no transaction statement
  does while a resource is open.
- The host's rollback at the instance's end ends a transaction SQLite rolled
  back without a statement and does not report it as left open. The state
  belongs to the open database, so a reopened database starts without it.
- The rules and the texts are in `torchsnap-gadget-sql` (`batch.rs`), and
  the SDK's SQL fake follows them.

## Consequences

- A gadget built for gadget API 0.13 does not load. It declares
  `api = "0.14"` and is built again against the 0.14 SDK, and a `match` on
  `SqlError::Full`, `TooLarge` or `Busy` takes a text: `Full(_)`.

- A gadget that passes errors on with `?` stops at the first failure and
  never writes outside its transaction. One that ignores the failure gets
  `invalid-statement` on its next call instead of a write in autocommit
  mode.
- A gadget that resolves a constraint with `OR ROLLBACK` inside a transaction
  must end the transaction before its next call.
- A transaction begun with `SAVEPOINT` that SQLite rolled back ends with
  `ROLLBACK`, not with `RELEASE`.
