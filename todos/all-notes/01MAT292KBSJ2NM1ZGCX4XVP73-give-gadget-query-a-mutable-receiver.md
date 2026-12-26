---
title: "Give `Gadget::query` a mutable receiver"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [cleanup, simplification, api-design]
---
# Give `Gadget::query` a mutable receiver

One reviewer of the cleanup review of 2026-12-26 found that `Gadget::query` takes `&self`, which makes gadgets keep ordinary state in a `RefCell`. Read in the code, not tried. Changes only the Rust SDK, in a way a gadget author sees. No WIT change.

## What is there now

- `gadgets/gadget-sdk/src/gadget.rs`: `fn query(&self, request: &QueryRequest) -> ..`, while `update` takes `&mut self`.
- `gadgets/gadget-sdk/src/runtime/mod.rs`, `query`: the runtime already holds the gadget mutably (`Lease::gadget` returns `&mut G`). It gives away less than it has.
- Three gadgets start work in `query` and must remember it: awake (`probe`), open-url (`pending`) and ZeroTier (`runtime`). Each has a `RefCell` for this and a comment that says why.
- The docs explain the workaround twice.

## Target

```rust
fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Self::Msg>, Cmd<Self::Msg>);
```

The three `RefCell`s become plain fields. A gadget that does not change state only changes the signature.

## To decide

- **Change the signature.** Price: one line in every gadget with a `query`, the template and the fixtures `views-gadget`, `rank-gadget` and `async-gadget` (rebuilt with `just build-test-fixtures`), and the docs.
- **Leave it.** `&self` tells an author that a query should not change much.

Recommendation: change it. Three of our own gadgets had to work around the signature, and the comment each one carries shows that the hint does not hold.

## Watch out

A query must not mark the catalog as changed. The SDK compares and publishes the catalog after calls that ran `update`, not after a plain query. Doing it there would build the list at every keystroke. The docs of `Gadget::catalog` already say so; keep that sentence and keep the runtime from calling `mark_dirty` in `query`.

## Price in the docs

torchsnap-docs, branch `next`: `development/search.mdx` (the paragraph on `RefCell`, the examples, the paragraph on when the catalog is sent) and `development/interfaces/exports.mdx` (the signature list and the paragraph below the event table). A `CHANGELOG.md` entry.

## Tests

The tests of the three gadgets and `gadget-sdk/src/runtime/tests.rs` hold the behaviour. `catalog_tests.rs` has a test that a query without an update publishes nothing. Add one where the query changes a field that the catalog reads.

Effort: small.

## Relations

- Relates to: [Let SQL transactions lend the `SqlHandle` and return `Row` from every query](01MAT292G5SQQPWD7D1VSV1NEP-let-sql-transactions-lend-the-sqlhandle-and-return-row-from-every-query.md), best in the same release
