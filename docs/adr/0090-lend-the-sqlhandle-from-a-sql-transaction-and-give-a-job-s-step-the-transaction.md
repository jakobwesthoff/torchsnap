# 90. Lend the SqlHandle from a SQL transaction and give a job's step the Transaction

Date: 2026-12-27

## Status

Accepted

Amends [59. Give gadgets batch statements, transactions and file readers](0059-give-gadgets-batch-statements-transactions-and-file-readers.md)

Amends [60. Offer chunked, resumable jobs in the gadget SDK on top of tasks](0060-offer-chunked-resumable-jobs-in-the-gadget-sdk-on-top-of-tasks.md)

## Context

The SDK had three types that run SQL, `SqlHandle`, `Transaction` (ADR 59) and
the job's `Tx` (ADR 60), each with its own `execute`, `query` and
`execute_batch`. A function written for a connection did not run in a
transaction, so the dictionary gadget had a trait over `SqlHandle` and `Tx`,
and the job store took closures. `query` returned lists of values, and the
typed `Row` came only from the free functions `query_one` and `query_all`,
which take a `&SqlHandle`.

## Decision

- `Transaction` dereferences to the `SqlHandle` it borrows. It keeps
  `execute_batch` as a method of its own, which never tries to begin a
  transaction.
- `SqlHandle::query` returns `Vec<Row>` and `SqlHandle::query_one` returns
  `Option<Row>`. The free functions `query_one` and `query_all` are removed.
- `Tx` is removed. `Job::step` and `Job::clean_up` get `&Transaction<'_>`,
  begun `immediate` by the driver. `commit` and `rollback` take the
  transaction by value, so a step, which only borrows it, cannot end it.

## Consequences

- A function that takes `&SqlHandle` runs on a connection and in a
  transaction.
- Every gadget that uses SQL changes its source. The gadget API (WIT) does
  not change.
- `begin` and `vacuum` of the handle can be called on a transaction. The host
  refuses both while a transaction is open, with `InvalidStatement`, so the
  mistake shows when the gadget runs and not when it compiles.
- A step's editor offers `commit` and `rollback`, and the compiler refuses
  them.
