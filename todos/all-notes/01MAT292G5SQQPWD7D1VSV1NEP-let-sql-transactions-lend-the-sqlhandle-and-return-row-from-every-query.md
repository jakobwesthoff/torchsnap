---
title: "Let SQL transactions lend the `SqlHandle` and return `Row` from every query"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [cleanup, simplification, api-design]
---
# Let SQL transactions lend the `SqlHandle` and return `Row` from every query

From the cleanup review of 2026-12-26, found by one reviewer as two findings and joined here because they change the same calls. Read in the code, not tried. The SDK has three types that run SQL, each with its own copy of `execute`, `query` and `execute_batch`, and the typed `Row` works with only one of them. Changes only the Rust SDK, in a way a gadget author sees. The WIT and `gadgets/released-api/` stay.

## Changes a decision

ADR 0060 (Offer chunked, resumable jobs in the gadget SDK on top of tasks) says that a job's step gets a `Tx`, which wraps the transaction of ADR 0059 and has no commit, so that only the driver can end the chunk.

- **What it wanted.** A step must not commit, since the driver writes the checkpoint into the same transaction first.
- **What it costs today.** A type of its own that repeats three methods, and a trait in the dictionary gadget only to cover both `Tx` and `SqlHandle`.
- **Why it can change.** `Transaction::commit` and `Transaction::rollback` take `self` by value. A step that gets `&Transaction<'_>` cannot call them: Rust does not move a value out of a reference. The guarantee stays without the wrapper.
- **What would be lost.** Names in the editor: a step's author sees `commit` and `rollback` offered, and the compiler refuses them.
- **What the amending ADR would say.** A step gets `&Transaction<'_>`. The driver keeps the transaction and is the only one that can end it.

## What is there now

- `gadgets/gadget-sdk/src/sql_storage.rs`: `Transaction` holds a `&SqlHandle` and forwards `execute` and `query` to it.
- `gadgets/gadget-sdk/src/jobs/mod.rs`: `Tx` forwards all three to `Transaction`.
- `gadgets/gadget-sdk/src/jobs/store.rs`: the closure types `RunQuery` and `RunExecute` exist so that its functions run on a connection or in a transaction. `driver.rs` and `jobs::status` build such closures in about a dozen calls.
- `gadgets/app-torchsnap-dictionary/src/sql.rs`: the trait `Sql` has two implementations, for `SqlHandle` and for `Tx`. Its comment says tests need it to fail a statement at a chosen point, "which the host's own fake does not offer". The fake does offer it (`Fakes::fail_sql_after`), the dictionary's tests use it, and no test implements the trait.
- `query` returns `Vec<Vec<SqlValue>>`. The typed `Row` comes only from the free functions `query_one` and `query_all`, which take a `&SqlHandle`. So the calculator, the dictionary and the job store match on `SqlValue` by hand, with helpers such as `expect_text`, `first_text` and `HistoryRow::from_columns`.

## Target

```rust
impl Deref for Transaction<'_> {
    type Target = SqlHandle;
    fn deref(&self) -> &SqlHandle { self.handle }
}

impl SqlHandle {
    pub fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, SqlError>;
    pub fn query_one(&self, sql: &str, params: &[SqlValue]) -> Result<Option<Row>, SqlError>;
}
```

A helper takes `&SqlHandle` and works on a connection and in a transaction. These go: `Tx`, the forwarding methods, `RunQuery` and `RunExecute`, the free functions, the dictionary's `Sql` trait, and most of the matching by hand.

## To decide

1. **Do both parts, `Tx` included.** Price: a break for every gadget that uses SQL, the job fixture, the docs pages, and the ADR.
2. **Keep `Tx` and give it a `Deref` as well.** No change to what a step can call by mistake, but the type stays.
3. **Only return `Row` from `query`.** The three copies stay.

Recommendation: 1. It removes the most, and the compiler still keeps a step from committing.

## Watch out

- Through `Deref`, `begin` and `vacuum` become callable on a transaction. The host refuses both there with `InvalidStatement`, so a compile error becomes an error at run time.
- `SqlHandle::execute_batch` opens a transaction of its own for a batch it has to split, and joins an open one when that fails. `Transaction::execute_batch` skips the attempt. Keep it as the one method of its own, or check that the detour changes nothing.
- The `compile_fail` doctest on `Tx` moves to `Job::step` and must fail for the right reason: a move out of a reference (E0507).
- The dictionary's trait also gives `Tx` a `vacuum` that always fails. Nothing needs it.

## Price

- Gadgets: bangs, calculator, dictionary, ZeroTier, the template. Fixtures: `job-gadget` and any other fixture on the SDK that queries. A changed fixture needs `just build-test-fixtures`.
- torchsnap-docs, branch `next`: `development/interfaces/imports.mdx` (the function table, "SDK helpers", the example) and the job example in `development/interfaces/exports.mdx`.
- A `CHANGELOG.md` entry.
- Best landed in one release with the other changes to the Rust SDK from this review, so gadgets and docs are touched once: `query` with `&mut self`, the removed hooks and, if accepted, the job that owns its state.

## Tests

`sql_storage_tests.rs`, `jobs/tests.rs`, `testing/tests.rs` and the dictionary's `import_job_tests.rs` hold the behaviour. Add one that passes a `&Transaction` to a function that takes `&SqlHandle`.

## Against it

`Deref` on something that is not a smart pointer is debated in Rust. Here the transaction does nothing but borrow the handle, so I think it fits.

Effort: medium.

## Relations

- Relates to: [Load the bang list with a transaction and a batch statement](01MAT292D46H9XHYFN51PE24G3-load-the-bang-list-with-a-transaction-and-a-batch-statement.md), which can land before this one
