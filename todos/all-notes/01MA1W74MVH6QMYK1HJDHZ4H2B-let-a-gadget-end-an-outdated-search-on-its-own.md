---
title: "Let a gadget end an outdated search on its own"
kind: investigation
component: gadget-host
horizon: someday
origin: discussion
tags: [performance, api-design, concurrency]
---
# Let a gadget end an outdated search on its own

When the user types on, the host does not stop a gadget's running `query.answer`: the older search runs to its end, its rows go to a sink the launcher already closed, and the entry store drops them by generation. A newer search of the same gadget waits for the store meanwhile, and after 500 ms it skips the gadget and is owed a rerun (ADR 44, "Busy gadget"). This todo records whether the host could end the outdated search instead, what stands in the way, and a design that does it without stopping the call from outside.

## Findings

- Stopping a call from outside kills the instance in wasmtime 51.0.1, as ADR 45 says. A failed component call marks the store trapped (`src/runtime/component/func.rs`, `call_impl`), and from then on every entry fails with `Trap::CannotEnterComponent` (`src/runtime/vm/traphandlers.rs`).
- There is no trap-free way to stop from outside. `UpdateDeadline::Yield` works only for `*_async` calls; the runtime calls synchronously with `set_max_fibers(0)` (`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`, `instantiate`). Dropping a suspended `call_async` future marks the store trapped as well (`src/runtime/fiber.rs`, `Drop for FiberFuture`). Keeping the future holds the store, so nothing else can enter.
- Component-model async offers no way out: wasmtime's docs for `call_concurrent` say a task can only be cancelled by dropping the store, and that a cancellation request (wasmtime issue #11833) is not implemented. Torchsnap does not build that feature (ADR 44).
- A call that returns on its own is an ordinary return. The host already knows when a search is outdated: `WasmGadgetInstance::newest_search` holds the newest `(generation, sequence)` (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`). The busy skip in `WasmGadgetBridge::search_ordered` (`bridge.rs`) returns before the key is recorded, and a refresh (`SearchOrder::Latest`) records none.
- A guest cannot observe anything today: `query.answer` is synchronous, the SDK calls the gadget's `query(&self, ..)` once (`gadgets/gadget-sdk/src/adapter.rs`, `query`), and no host import reports search state.
- No bundled gadget's `query` waits on the network or a command; the WIT has only `start` and `take` for them. Bundled queries parse text and do at most one SQL lookup or cache read (calculator, bangs, open-url, awake). hello-world (not bundled) ranks 50 000 petnames per keystroke. No query duration has been measured.
- Host calls can be cut without a trap: an SQL statement stopped at its deadline reaches the gadget as a `sql-error` (`crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs`, `sql_failure`). SQLite sees an interrupt only at the end of a loop or a row, so a statement without a loop runs on.

## Options

1. Do nothing. Latest-wins elision skips queued older searches, and the 500 ms skip with its owed rerun bounds what a slow query costs the user.
2. Cooperative check. An ungated host import `outdated: func() -> bool` answered from a flag the instance shares with the store state, like the abort flag. The runtime sets it when a newer key is recorded (moved before the busy skip), clears it when a search takes the store, and treats an outdated answer like an overtaken one (`None`). The SDK offers `QueryRequest::is_outdated()` and a stop closure on `ui::Matcher::rank`. Needs a minor bump of both WIT packages, which before 1.0 refuses every gadget of the previous minor, and an ADR that amends ADR 44.
3. Option 2 plus a host cut for SQL: the outdated flag in `StatementBounds`, so a looping statement of an outdated search fails with a `sql-error`. A statement then fails for a reason the gadget did not cause, writes in `query` included.
4. Kill and restart the instance at each outdated search. Loses the gadget's state and runs its start again; not a cancellation.

The 500 ms skip keeps a job under options 2 and 3: lane calls holding the store, gadgets that never check, guest CPU between checks, SQL without a loop.

## Decisions

Decided on 2026-12-17:

- Parked. Nothing is built now.
- When it is built, it is option 2: an ungated host import that answers
  whether the running search is outdated, and an SDK method on the
  request (`QueryRequest::is_outdated()`) that a gadget checks in its own
  loop.
- The host does not cut SQL statements of an outdated search (option 3
  is out for now).
- The 500 ms skip of ADR 44 stays as it is.

## Revisit when

A gadget's `query` is measured to hold the store long enough that a newer
search waits on it or the 500 ms skip shows, or a gadget author asks for a
way to stop an outdated search.
