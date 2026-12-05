---
title: "Roll back a gadget's open SQL transaction when its instance ends"
kind: bug
component: gadget-host
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling]
---
# Roll back a gadget's open SQL transaction when its instance ends

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F7, step U2). A gadget call that a bound stops, or that crashes, between the guest's own `BEGIN` and `COMMIT` leaves the gadget's SQLite connection inside that transaction. The connection outlives the instance, so the next instance inherits the open transaction and its writes are lost.

## Problem

The gadget's `SqlStorage` belongs to the slot's `ProvisionedCaps`, built once at load (`crates/torchsnap-core/src/gadget_host.rs` around lines 937-938) and handed to every instance (`crates/torchsnap-core/src/wasm/bridge.rs`, `ensure_instance`, `instantiate(Arc::clone(&self.caps))` around 164-168). Gadgets bracket work by hand with `execute("BEGIN")` and `execute("COMMIT")` (bangs `import_bangs`, `gadgets/bangs/src/lib.rs` around 361, 426 and 432). Crash teardown (`InstanceSlot::quarantine`, bridge.rs around 225-242) and `disable` (around 875-883) drop the instance, call `clear_caps` (which only drains the handle entries) and release the component. Nothing rolls an open transaction back: `rg "is_autocommit|ROLLBACK|rollback"` over `wasm/`, `storage/` and `caps/` finds only test names. Read in the code, not run, 2026-11-20.

U2 makes this path reachable on purpose: a call out of time traps at the next epoch check in guest code, typically between two statements, before the guest's own `ROLLBACK` runs. A statement that the progress handler interrupts is rolled back by SQLite itself; a trap between statements is not.

## Impact

Bangs' "Refresh bang database" exceeds its 10 s limit after `BEGIN` and `DELETE FROM bangs`, and the gadget is turned off. The user turns it on again: the new instance sees the half-filled table, its next `BEGIN` fails with "cannot start a transaction within a transaction", and every later write joins the stale transaction and is lost when the app quits. Calculator and zerotier history are written the same way.

## Suggested fix

`SqlStorage::rollback_open_transaction()`: when the connection is not in autocommit, `ROLLBACK`, with a warn record naming the gadget. Call it on every end of an instance: `quarantine`, `disable` and the failed-enable arms (bridge.rs around 838-853). ADR 0112 gains one sentence: an instance's end rolls back what it left open.

## Test

A bridge test with a fixture call that runs `BEGIN`, an insert, then traps: after the crash and a re-enable, a `BEGIN` succeeds and the insert is not visible (red today). A unit test of the helper in `sql_storage.rs`.

## Relations

- Relates to: [Decide whether the SQL storage interface needs a transaction wrapper](01KRXRG2XE9JQHB0HGCTVBSSKD-decide-whether-the-sql-storage-interface-needs-a-transaction-wrapper.md), a host-run transaction would close this path from the other side
