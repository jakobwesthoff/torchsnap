---
title: "Overlap the quit steps that run one gadget after another"
kind: improvement
component: gadget-host
impact: low
horizon: someday
origin: review
tags: [gpui-rewrite, concurrency, performance]
---
# Overlap the quit steps that run one gadget after another

At quit, `disable_slots_within` (`crates/torchsnap-gadget-host/src/lib.rs`) shares one 3 s deadline among all gadgets and cuts every busy one at it. Everything after the cut still runs one gadget after another: the wait of a gadget whose call ignores the cut, the guest's own `disable()`, the rollback of an open SQL transaction and the close of its database. Each step is bounded on its own, but their sum grows with the number of gadgets.

## Problem

The shared deadline and the cut at it have landed (`9c2b795e`). `disable_slots_within` starts a scoped watchdog thread (`std::thread::scope`) that, at the deadline, calls `abort_calls` on every slot that is still running or is marked `disabling`. The `disabling` flag is set before `running` is cleared.

The loop after the watchdog in `disable_slots_within` still calls `WasmGadgetBridge::disable_by(deadline)` (`crates/torchsnap-gadget-runtime/src/bridge.rs`) for one slot after another on the quitting thread. Read in the code, not reproduced (2026-11-20, widened 2026-11-21). Per slot, in order:

1. **A call that ignores the cut.** `disable_by` waits up to 1 s (`abort_wait`) for the cut call and then up to 1 s more for the release of the capabilities on a thread it leaves behind: about 2 s per such gadget (found in the R3 diff review of 2026-11-20, finding A5, narrowed by `9c2b795e`).
2. **The guest's `disable()` after the shared deadline is not cut.** The watchdog fires once, at the deadline. A slot whose `disable_by` starts after the deadline finds its gadget idle, so `instance.disable()` runs under its own limit, `CallClass::Quick`, 2 s, with no cut. N gadgets with a slow `disable()` add up to 2 s each.
3. **`clear_caps` runs on the quitting thread** (`WasmGadgetInstance::clear_caps`, `crates/torchsnap-gadget-runtime/src/runtime/instance.rs`), under the store lock, and does the two SQL steps below.
4. **`GuestDatabase::rollback_open_transaction`** (`crates/torchsnap-storage/src/guest_sql/mod.rs`) runs only when the gadget left a transaction open, bounded by `HOST_STATEMENT` (2 s) plus `GRACE` (250 ms).
5. **The drop of `GuestDatabase` waits up to `CLOSE_WAIT`, 500 ms,** for its worker to close the connection; a database that was given up is not waited for.

Measured for steps 4 and 5 on a C build of the bundled SQLite 3.53.2 with the connection settings of a gadget database (WAL, `synchronous=normal`, `cache_size=-2000`) on an Apple M4 Pro, 2026-11-21: closing took 16 ms after a 1 GB commit, 63 ms after rolling back a 1 GB transaction and at most 1 ms after a 100 MiB commit. Only a WAL that nobody checkpointed reached the wait: 0.73 s for 1 GB with `wal_autocheckpoint=0`, which a gadget cannot set (it is not among the settable pragmas in `gadgets/gadget-sql/src/policy.rs`), and every commit checkpoints. So in practice steps 4 and 5 add tens of milliseconds per gadget, and steps 1 and 2 dominate.

## Goal

The steps after the shared deadline overlap across gadgets, so quit ends within the deadline plus one abort window, one release wait and one `disable()` limit, however many gadgets there are.

## Proposal

Run the `disable_by` of each slot on its own scoped thread in `disable_slots_within`; that overlaps all five steps at once. The watchdog already is the scoped-thread form for the cut, so the per-slot threads are the remaining step. Alternatively split `disable_by` into a part that does not wait and one shared wait followed by the bounded `clear_caps`; step 2 then also needs the guest `disable()` cut at a shared deadline of its own. A shared abort deadline inside `disable_by` was tried in the R3 fix batch and rejected: it left a second stuck gadget no abort window at all. An SQL-only overlap of the close waits (a scope in `crates/torchsnap-storage/src/guest_sql` that parks each database's exit signal and waits for all at once) was considered and not taken, since the measured close cost is small.

## Done when

Tests beside `quit_cuts_every_stuck_gadget_at_the_deadline_without_waiting_for_the_others` (`crates/torchsnap-gadget-host/src/lib.rs`) with several fake gadgets show the quit ends within the deadline plus one abort window and one release wait when their `disable_by` ignores the cut, and within the deadline plus one `disable()` limit when each gadget's `disable()` is slow. ADR 0097's sentence on the quit bound states the result.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.
- 2026-11-20, lead: the cut of every busy gadget at the shared deadline landed in `9c2b795e`; the remaining sequential wait for gadgets that ignore the cut is parked.
- 2026-11-21, lead: widened to every sequential step of the quit; no SQL-specific overlap of the close waits.

## Revisit when

A quit with more than one gadget stuck in host code, or with several slow `disable()` calls, is seen taking several seconds longer than the deadline plus one abort window, or a host import is found that does not end on the abort flag.
