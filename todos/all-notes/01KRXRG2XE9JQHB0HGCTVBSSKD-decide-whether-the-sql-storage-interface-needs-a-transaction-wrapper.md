---
title: "Decide whether the sql-storage interface needs a transaction wrapper"
kind: investigation
component: gadget-sdk
tags: [api-design]
---
# Decide whether the sql-storage interface needs a transaction wrapper

Gadgets manage SQLite transactions by hand with `db.execute("BEGIN", &[])`, `COMMIT` and `ROLLBACK`. This investigation evaluates whether the `sql-storage` WIT interface or the SDK should provide a dedicated transaction mechanism, and which option, if any, to adopt.

## Today (checked 2026-11-20)

- The `sql-storage` interface of `torchsnap:host` (`gadgets/gadget-sdk/wit/deps/host/host.wit`) has a `sql-handle` resource with `execute` and `query` only.
- The SDK wrapper `gadgets/gadget-sdk/src/sql_storage.rs` adds `Row`, `query_one` and `query_all`; its module comment leaves `transaction(|tx| ...)` "for a future iteration once gadget authors actually motivate them".
- The host has a transaction helper for its own stores (`SqlStorage::transaction` and `SqlTransaction` in `crates/torchsnap-core/src/storage/sql_storage.rs`), which gadgets cannot reach.
- One gadget brackets by hand: bangs' `import_bangs` (`gadgets/bangs/src/lib.rs`) wraps about 13 000 INSERTs in `BEGIN`/`COMMIT` and runs `ROLLBACK` on failure; its comment names the missing wrapper as the reason. The bracket sits in a synchronous function, so no `.await` falls inside it.

## Options

- A `transaction` resource in the WIT with automatic rollback on drop or error.
- A `with_transaction(callback)` style wrapper, if that is expressible in WIT.
- Keeping transactions manual in the WIT and adding an SDK helper (`sql_storage::transaction(&db, |tx| ...)`) that issues the bracket and rolls back on `Err`.

## Open questions

- Is there a WIT-idiomatic way to express scoped resources with cleanup semantics?
- Since step R3 a gadget's code runs in tasks that wait across calls (`Cmd::task`, `fetch_async`). A manual `BEGIN` before an `.await` keeps the transaction open across calls of the gadget's lane while the task waits, with every write of other calls inside it. A synchronous closure-style SDK helper cannot hold a transaction across an `.await`; does that settle the shape?
- Would a wrapper add meaningful safety beyond that, given single-threaded guest execution?
