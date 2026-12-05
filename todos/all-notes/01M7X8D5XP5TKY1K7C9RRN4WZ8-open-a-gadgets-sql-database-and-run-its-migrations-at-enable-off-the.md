---
title: "Open a gadget's SQL database and run its migrations at enable, off the main thread"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, rewrite-review, performance]
---
# Open a gadget's SQL database and run its migrations at enable, off the main thread

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding O3, step U2). Every installed gadget with SQL storage opens its database and runs its migrations while the app starts, on the GPUI main thread, whether the gadget is switched on or off. A migration that runs into its 10 s bound stalls every launch by 10 s.

## Problem

`crates/torchsnap-core/src/gadget_host.rs`, `build_provisioned_caps` (around lines 855-877), opens the database with `SqlStorage::open_bounded` under a deadline of `migration_time_limit()` (10 s, around 702-708). Provisioning runs from `load_single_wasm_gadget` (`crates/torchsnap-core/src/gadget_loader.rs` around 380-402) for every installed gadget, with no check of its switch, inside `adapters::core::start` (`crates/torchsnap-app/src/adapters/core.rs` around 351, which takes `cx: &mut App`), on the main thread before the tray exists. A migration that hits the bound fails the open, and the next launch pays the 10 s again. Read in the code, 2026-11-20. Before U2 such a migration stalled forever; ADR 0118 bounds it but does not say where the time is spent.

## Impact

A careless or hostile gadget with a migration that never finishes (an unbounded `WITH RECURSIVE`, a huge `INSERT ... SELECT`) delays every launch by 10 s: no menu bar icon, no shortcut. Turning the gadget off does not help, and the gadget shows only as a load failure.

## Suggested fix

`SqlStorageCap` opens the database and runs the migrations lazily, at the gadget's enable, on the thread that runs enable (core's blocking pool), keeping the 10 s bound. A switched-off gadget opens nothing, and the start never waits for gadget SQL. ADR 0118 says where migrations run.

The caps and their `SqlStorage` are shared by every instance of the gadget's slot; the rollback of an open transaction at an instance's end (todo `01M7X8619T4GD8M1J4MCZZ35CM-roll-back-a-gadgets-open-sql-transaction-when-its-instance-ends.md`) works on the same object.

## Test

- A switched-off WASM gadget whose migration loops (`WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c`) loads without creating `storage.sqlite3` (red today: provisioning opens and migrates).
- An enabled one fails its enable with the time-limit text.
