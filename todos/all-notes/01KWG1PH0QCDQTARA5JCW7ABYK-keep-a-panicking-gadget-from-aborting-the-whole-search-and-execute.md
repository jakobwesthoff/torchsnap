---
title: "Keep a panicking gadget from aborting the whole search and execute pipeline"
kind: bug
component: gadget-host
---

# Keep a panicking gadget from aborting the whole search and execute pipeline

The search path of the host unwraps the `JoinHandle` result of gadget code on the blocking pool with an `expect` that panics. A panic in any single gadget's `search()` or `entries()` therefore aborts the host task that handles the request, which stops the search result stream and drops other gadgets' results. Read in the code, not reproduced. The execute path and the settings delivery are fixed since the rewrite; the three search sites remain, and step R3 of the gadget rebuild added a fourth.

## Problem

Four places run gadget code with `spawn_blocking` and unwrap the result with a panic-on-panic `expect` (`crates/torchsnap-gadget-host/src/lib.rs`, checked on 2026-11-20, and at HEAD 2026-12-05: `expect` sites at around lines 1651, 2045, 2109 and 2162):

- prefix search in `GadgetHost::search`: `.expect("prefix search task not panicked")`
- catalog search in `GadgetHost::search`: `.expect("catalog search task not panicked")`
- query fan-out in `GadgetHost::search`: `result.expect("query search task not panicked")`
- R3's search refresh for one gadget, `GadgetHost::refresh_run`: `.expect("refresh search task not panicked")`

A panic inside any single gadget's `search()` / `entries()` (a native gadget bug, or a WASM-bridge panic such as the poisoned-mutex cascade described in the related todo) therefore re-panics the *host* task handling the whole request:

- In `search()`, the panic unwinds the async task before `SearchMessage::Done` is sent. The launcher's result stream never terminates for that generation, so the search keeps showing as running.
- In the query fan-out specifically, one panicking gadget discards the not-yet-drained results of every other gadget in the `JoinSet`.

The comment on the test `MockGadget` in `crates/torchsnap-gadget-host/src/lib.rs` shows the trait contract assumes well-behaved gadgets. For third-party WASM gadgets that assumption doesn't hold, and the bridge itself has known panic paths.

The four places use `tokio::task::spawn_blocking` or `JoinSet::spawn_blocking` directly (checked on 2026-12-26). Other places in the same file use `torchsnap_base::runtime::spawn_blocking`, which runs the work inside `panics::recovering`. The panic still comes back as a `JoinError`, so the wrapper is no fix by itself, but the fix should use it at the three places that start a single task.

## Already fixed

- Execute: `GadgetHost::execute` is a plain synchronous call now, with no `JoinHandle` to unwrap.
- Settings delivery: `catch_unwind` guards each reaction in `crates/torchsnap-gadget-host/src/settings_dispatch.rs` and each gadget callback in `crates/torchsnap-gadget-host/src/lib.rs`. Tests `a_panic_in_setting_changed_leaves_the_slot_delivering` and `a_panic_keeps_the_rest_of_its_batch` cover it.

## Impact

One faulty gadget degrades the entire launcher search for every keystroke that reaches it, instead of being isolated. Search appears to hang (missing `Done`) or silently drops other gadgets' results.

## Suggested fix

Treat `JoinError::is_panic()` as "this gadget produced no results": log which gadget panicked, optionally flip its `enabled` flag (self-quarantine, matching the existing enable-failure pattern in `enable_gadget` in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`), and continue draining the JoinSet. `Done` must be sent on all paths. Write the regression test first with a `MockGadget` whose `search` panics: it must show that `Done` arrives and that the other gadgets' results are delivered. A second test for `refresh_run`: a panicking gadget's refresh leaves the shown results and the host task alive.

## Relations

- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md), one of the WASM-bridge panic paths that reach this pipeline.
