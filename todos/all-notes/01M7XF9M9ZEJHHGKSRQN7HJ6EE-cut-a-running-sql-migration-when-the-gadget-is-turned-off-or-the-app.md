---
title: "Cut a running SQL migration when the gadget is turned off or the app quits"
kind: improvement
component: gadget-host
impact: low
origin: implementation
tags: [gpui-rewrite, concurrency]
---
# Cut a running SQL migration when the gadget is turned off or the app quits

Found while moving the database open to enable (`3f62916b`, 2026-11-20,
see its commit body). A gadget's migrations run when it starts, and only
their 10 second deadline stops them. A turn-off or a quit that comes
meanwhile does not cut them, unlike a guest SQL statement, which ends on
the call's abort flag (ADR 0119).

## Goal

A turn-off or quit during a gadget's start ends its migrations within
ADR 0119's abort window instead of waiting up to 10 seconds.

## Proposal

`SqlStorageCap::open` (`crates/torchsnap-core/src/caps/sql_storage.rs`)
builds its `StatementBounds` with `abort: None`. It is called from the
bridge's start (`crates/torchsnap-core/src/wasm/bridge.rs`, the database
open before `ensure_instance`). Pass the abort flag that a turn-off and
quit set for the start into `open`, the way the `sql-storage` import
passes `self.budget.abort_flag()`
(`crates/torchsnap-core/src/wasm/runtime/host/sql.rs`). Test: a
migration that loops ends soon after a turn-off, with the deadline far
away.

## Open questions

- Which abort flag covers the start before the instance exists; the
  budget's flag belongs to a call on the instance.

## Relations

- Relates to: [Overlap the quit waits of gadgets whose calls ignore the cut](01M7X6VQ9QWJ0ZW5BGDRJWEY5V-overlap-the-quit-waits-of-gadgets-whose-calls-ignore-the-cut.md), another wait that holds the quit
