# 145. Refuse a gadget's calls after SQLite rolled back its transaction until the gadget ends it

Date: 2026-12-08

## Status

Accepted

## Context

A gadget can put several writes into a transaction, so that either all of
them are stored or none (ADR 141). When one of the writes fails, usually only
that one is undone. The transaction stays open, and the gadget decides how
to go on.

But after some failures, SQLite undoes the whole transaction and ends it, a
rollback. This can happen when a write finds no more room in the database,
or when a statement is stopped at its time limit. Whether SQLite does it
depends on the statement, so the gadget can't tell in advance.

If the gadget doesn't notice, it goes on writing, now without a transaction.
SQLite then stores each of these writes at once, while the ones from before
the failure are gone. The database ends up half written. The gadget only
learns of it at its `COMMIT`, which fails because no transaction is open any
more.

## Decision

**After such a rollback, the host refuses every call that runs SQL, until
the gadget has ended the transaction.** The host, the part of Torchsnap that
runs the SQL, notices the rollback itself: there was a transaction before
the failed call, and there is none after it. The error of the failed call
says that SQLite rolled the transaction back.

Queries are refused as well. They would show the database without the writes
of the transaction, while the gadget still counts on them.

**The gadget ends the transaction in the way it began it.** For a
transaction from `begin`, it calls `rollback` or drops it. For one that it
began with a `BEGIN` statement, it sends a `ROLLBACK`. Both succeed,
although SQLite has nothing left to undo. A commit ends the transaction too,
but it fails, because nothing was stored.

## Consequences

- A gadget that stops at the first error is always safe. One that ignores
  the error gets another one at its next call, instead of half written data.
- A gadget can ask for the rollback itself by writing `OR ROLLBACK` into a
  statement. It then also has to end the transaction before its next call.
- A transaction that began with `SAVEPOINT` needs a `ROLLBACK` in this case.
  The `RELEASE` that normally ends it is refused.
- Every error of the SQL interface has to carry a text. A new kind of error
  without one could not tell the gadget about the rollback.
