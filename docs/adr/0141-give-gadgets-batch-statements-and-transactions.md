# 141. Give gadgets batch statements and transactions

Date: 2026-12-07

## Status

Accepted

## Context

A gadget often writes many rows at once. The bangs gadget, for example,
stores about 13,000 search shortcuts. With one call per row, each row goes
to the host, the part of Torchsnap that runs the SQL, on its own, and SQLite
prepares the same statement anew each time.

Such rows also belong together: either all of them are stored, or none. SQL
has transactions for this. They start with `BEGIN`, and `COMMIT` saves what
was written since. But when the gadget cancels the task that sent the
`BEGIN`, nobody sends the `COMMIT` any more. The transaction stays open
until the gadget ends, and everything it writes meanwhile is lost then.

## Decision

**A gadget can hand over one statement with many rows.** `execute-batch`
prepares the statement once and runs it for each row. It takes a single
`INSERT`, `UPDATE`, `DELETE` or `REPLACE` and nothing else.

A batch is stored completely or not at all. When one row fails, the host
undoes the rows before it, and the error names the failing row. This is
different in a transaction that the gadget has begun. There the batch stops
at the failing row, the rows before it stay, and the gadget decides whether
to keep them.

**A transaction is an object that the gadget holds.** `begin` returns it,
and its `commit` or `rollback` ends it. When the gadget drops it without
either, the host rolls it back at once. This also happens when a task that
holds it is cancelled, so no transaction stays open by accident.

While the gadget holds a transaction, the host refuses a second one. It also
refuses the SQL statements that control transactions, such as `BEGIN` or
`COMMIT`, since they would end the transaction without its object knowing.

**In the SDK, a transaction can be used like the connection itself.** The
SDK is the library gadgets are written with. Its `Transaction` lends the
`SqlHandle` it was begun on. So a function that takes a `SqlHandle` runs
with and without a transaction, and nobody has to write it twice.

## Consequences

- A batch has the time limit of its call (ADR 114). The host checks it
  between two rows.
- All rows of a call count towards the 48 MiB that a gadget may hand the
  host in one call (ADR 112). The SDK therefore splits a batch of more than
  8 MiB into several calls and puts a transaction around them.
- `SqlHandle` also has `begin` and `vacuum`, which the host refuses in a
  transaction. The compiler accepts them there, so the mistake only shows
  when the gadget runs.
- A gadget can still send a `BEGIN` of its own. The host can't tell which
  task it belongs to, so it rolls such a transaction back only when the
  gadget ends.
