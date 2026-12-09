---
title: "Mutex-poisoning `expect`s turn one panic into a permanent cascade"
kind: improvement
component: gadget-host
status: needs-discussion
tags: [concurrency]
---
# Mutex-poisoning `expect`s turn one panic into a permanent cascade

A panic inside a host import can wedge a gadget permanently, because every later call into that gadget panics on a poisoned lock. The pattern is codebase-wide, and the cost is that the gadget cannot even be disabled until the app restarts.

## Problem
Every guest call takes the store with `self.store.lock().expect("store not poisoned")` (`WasmGadgetInstance` in `crates/torchsnap-gadget-runtime/src/runtime/instance.rs`, the two places that lock the store). The same pattern guards the archive mutex (`ArchiveSource` in `crates/torchsnap-gadget-services/src/gadget_source/source.rs`, `expect("archive mutex not poisoned")`). Checked on R3's branch `rw-r3async` (2026-11-20).

If any host-import implementation panics while a guest call holds the store lock (host imports execute inside `call_search`/`call_update` with the lock held), the mutex is poisoned. From then on, every future call into that gadget panics at the `expect`, including `disable()`. That means the gadget cannot even be cleanly shut down or reloaded. One panic converts a single failed call into a permanently wedged gadget.

Since R3 a call on the gadget's lane runs inside `catch_unwind` (`GadgetLane` in `crates/torchsnap-gadget-runtime/src/runtime/lane.rs`), so the first panic and every later one on the lane end as `LaneError::Panicked` ("the gadget's call failed in the host") instead of killing a thread. The poisoned store stays: a direct `search` call panics on its blocking-pool task (the todo "Keep a panicking gadget from aborting the whole search and execute pipeline" links this one), and `disable()` panics on the store lock. Some newer code recovers the guard instead (`unwrap_or_else(PoisonError::into_inner)` in `crates/torchsnap-gadget-runtime/src/bridge.rs`), so the codebase now has both strategies.

## Impact
Robustness: a transient bug in one host import (or in wasmtime-wasi) escalates to a wedged gadget that requires an app restart. Since gadgets are user-installable, "keep the host alive when a gadget path fails" is a stated design goal, and this pattern undermines it.

## Proposal
Pick a deliberate poisoning strategy and apply it uniformly. Either:
- recover the guard (`lock().unwrap_or_else(|p| p.into_inner())`) and mark the instance dead so the bridge disables the gadget. This is sound here because `GadgetState` has no invariant that survives a half-finished write, and the subsequent instance teardown discards it; or
- switch to `parking_lot::Mutex` (no poisoning) plus explicit health tracking.

A repo-wide grep for `not poisoned` shows the full call-site list (380 lines under `crates/` on 2026-12-05, tests included).
