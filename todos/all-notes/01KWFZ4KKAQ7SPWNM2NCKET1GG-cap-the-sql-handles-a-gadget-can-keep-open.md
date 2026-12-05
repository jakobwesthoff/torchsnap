---
title: "Cap the SQL handles a gadget can keep open"
kind: bug
component: gadget-host
impact: low
tags: [memory]
---
# Cap the SQL handles a gadget can keep open

A gadget can call the `sql-storage` import `connection()` without limit and keep every handle. Each call adds an entry to the instance's resource table and to `sql_handle_reps`, so a gadget that leaks handles grows host memory until it is disabled, and dropping a handle gets slower the more are open. Read in the code on R3's branch `rw-r3async` (2026-11-20), not reproduced.

The original todo was about two `expect`s in `connection()` that could panic inside the host. Both are dealt with: `0e637b68` made a failed `wasi_table.push` a trap (`.context("open a SQL handle")?`, the import returns `wasmtime::Result`), and `41eb0863` reworded the remaining `expect` on `caps.sql_storage` as the invariant it is: the interface gate admits the `sql-storage` import only for a gadget provisioned with the SQL capability.

## Problem

`GadgetState::connection` (`crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs`) pushes a `SqlHandleEntry` (an `Arc` clone of the gadget's one `SqlStorage`) into `wasi_table` and its rep into `sql_handle_reps` on every call. Nothing caps either. The resource table lives in host memory and is not charged to the guest's memory budget (`GuestLimiter` charges the store's linear memory and tables). `drop` removes the rep with `sql_handle_reps.retain(..)`, which is linear in the number of open handles. `clear_caps` (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`) frees them all at disable.

## Impact

Low: a hostile or buggy gadget can make the host's memory grow while it runs, bounded by how many host calls it makes within its call limits. Every handle shares the same `SqlStorage`, so there is no reason for a gadget to hold many.

## Suggested fix

Refuse a new handle past a small per-gadget limit (for example 16) with a trap whose text names the leak, and keep the reps in a `HashSet` (or rely on the table alone) so a drop is constant time. Longer term, `connection()` could return a `result` in the WIT so a refusal reaches the guest as an error rather than a trap; that is a change of the `torchsnap:host` package.

Test: a guest that calls `connection()` in a loop without dropping traps at the limit, and the host's table holds no more than the limit afterwards.

## Relations

- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md), the panic paths this todo started from
