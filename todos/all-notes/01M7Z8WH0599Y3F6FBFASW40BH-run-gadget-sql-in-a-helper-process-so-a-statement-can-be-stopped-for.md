---
title: "Run gadget SQL in a helper process so a statement can be stopped for good"
kind: improvement
component: gadget-host
horizon: someday
origin: discussion
tags: [concurrency, capabilities]
---
# Run gadget SQL in a helper process so a statement can be stopped for good

Each gadget's SQL connection lives on a thread of its own, `torchsnap-sql` (`crates/torchsnap-core/src/storage/guest_sql/mod.rs`). When a statement outlasts the call deadline, the host gives it up: the call traps and the gadget is turned off, but the worker thread keeps running until SQLite returns, because a thread cannot be killed safely. A process can. Running gadget SQL in a helper process would let the host stop a runaway statement for good. Jakob asked for this todo on 2026-11-21 (restrictions review, after asking why a SQL thread cannot simply be time-limited and terminated), as work for later.

## Problem

What a given-up statement still holds on `gpui-rewrite` (restrictions review, 2026-11-21): one CPU core, up to the 128 MiB of SQLite memory its connection may hold, and possibly the write lock of that one gadget's own database file. Until it ends, the gadget's database does not open again, so turning the gadget back on fails with "the gadget's previous SQL statement is still ending" (`crates/torchsnap-core/src/caps/sql_storage.rs`). The app, the launcher, the host's own databases and every other gadget are not affected.

## Proposal

Move the gadget connections into a separate helper process that the host talks to and kills when a statement must stop.

Costs:

- an IPC layer between the host and the helper, with its own failure modes;
- process start time for the helper;
- a second binary to build, sign and ship with the app.

## Revisit when

No trigger known; reconsider at the next sweep.
