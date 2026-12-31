# 59. Give gadgets batch statements, transactions and file readers

Date: 2026-12-07

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amended by [62. Refuse a gadget's calls after SQLite rolled back its transaction until the gadget ends it](0062-refuse-a-gadget-s-calls-after-sqlite-rolled-back-its-transaction-until-the-gadget-ends-it.md): after SQLite rolled a transaction back by itself, every call fails until the gadget ends the transaction.

Amended by [92. Lend the SqlHandle from a SQL transaction and give a job's step the Transaction](0092-lend-the-sqlhandle-from-a-sql-transaction-and-give-a-job-s-step-the-transaction.md): a `Transaction` lends its `SqlHandle`, so one function runs on a connection and in a transaction.

Amended by [119. Store blobs in a gadget's database](0119-store-blobs-in-a-gadget-s-database.md): a transaction can also store and delete blobs.

## Context

A gadget that writes many rows made one `execute` call for each: one round
trip to the database's worker and one prepare per row. Its transaction was a
pair of `BEGIN` and `COMMIT` statements, and a transaction left open stayed
open until the instance ended, also when the task that began it was cancelled
or replaced. A gadget could read a file only whole, up to 16 MiB. Bangs
wrapped about 13,000 INSERTs in a hand-written `BEGIN` and `COMMIT` for want
of a transaction wrapper.

## Decision

The `sql-storage` interface gets `execute-batch` and a `transaction` resource,
and the `filesystem` interface gets `open-read` and a `file-reader` resource.
Both come with the gadget API 0.13.

**Batches.**

- `execute-batch(sql, rows)` prepares one statement once and runs it for each
  row. The statement is a single INSERT, UPDATE, DELETE or REPLACE; any other
  statement, a `WITH` and a SELECT included, fails with `invalid-statement`
  before a row runs. The rule is in `torchsnap-gadget-sql`, so the SDK's fake
  keeps it too.
- With no transaction open, the host runs the batch in one of its own: a
  failing row undoes the batch. In an open transaction the batch joins it, a
  failing row stops it, and the rows before it stay for the gadget to keep or
  roll back.
- A failure carries the index of the failing row, or none when the batch
  stopped before its first row or ending its own transaction failed.
- The batch runs under the call's deadline and abort like a statement, which
  the host looks at between two rows.
- The rows count against the hostcall fuel of the call (ADR 45, 48 MiB). The
  SDK splits a batch above 8 MiB of lifted data into several calls and wraps
  them in a transaction of its own, so the batch stays atomic. When a
  transaction is open already, the calls join it.

**Transactions.**

- `begin(mode)` with `deferred` or `immediate` returns a `transaction` with
  `commit` and `rollback`. A transaction dropped without either is rolled
  back by the host at the drop, also when the task that held it was cancelled
  or replaced. A commit that fails leaves the transaction open.
- A second `begin` while a transaction is open, one begun by a `BEGIN`
  statement included, and a `BEGIN`, `COMMIT`, `END`, `ROLLBACK`, `SAVEPOINT`
  or `RELEASE` statement while one is open, fail with `invalid-statement`.
- A handle of a transaction that ended cannot end the next one.
- The end of the instance still rolls back what a transaction or a `BEGIN`
  left open.
- The SDK's `SqlHandle::begin` returns a `Transaction` that borrows the
  handle, runs the statements of the handle and rolls back when dropped.

**File readers.**

- `open-read(path)` opens a regular file under the checks of `read`: the
  allowlist, the canonical match, no symlink in any component and a regular
  file. The length of the file is no limit.
- The reader keeps the opened file. A rename over the path does not change
  what it reads. It answers `size-bytes` and `modified-unix-ms` as they were
  at the open, and `read-at(offset, max-bytes)` with at most 16 MiB a read,
  fewer only at the end of the file and none at or past it. More than 16 MiB
  fails with `too-large`.
- A gadget holds at most 8 readers. The count belongs to the gadget's
  capability, so the readers of an instance that ended are free again. A
  ninth `open-read` fails with `other`.
- A reader closes when the gadget drops it and when the instance ends.

## Consequences

- Every gadget built for 0.12 stops loading until it is rebuilt (ADR 26). The
  bundled gadgets are rebuilt with the app.
- A gadget that begins a transaction with a `BEGIN` statement keeps the old
  behaviour: the host cannot tie that transaction to a task, so it ends with
  the instance.
- The error of a failed `execute-batch` is a record with a row, not a
  `sql-error`.
- The SQL fake and the file fake of the SDK follow the same rules, with
  `Fakes::sql_batch_calls` and `Fakes::put_file_modified` for tests.
