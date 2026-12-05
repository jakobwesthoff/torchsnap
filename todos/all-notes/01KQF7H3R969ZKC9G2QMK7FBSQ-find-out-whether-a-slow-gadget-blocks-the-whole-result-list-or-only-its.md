---
title: "Find out whether a slow gadget blocks the whole result list or only its own row"
kind: investigation
component: backend
origin: incident
---

# Find out whether a slow gadget blocks the whole result list or only its own row

The open-url WASM gadget calls a host import in `LookupMode::Blocking`
that can take two seconds or more on a cold cache. The user reports that
during that wait the entire result list stays empty, and that later
searches stay empty too, even after the query is cleared and changed.
Two earlier explanations disagree on whether other gadgets are held back.
The answer decides whether a per-gadget queue fix (option A') is enough.

No host import blocks a gadget's call on the network any more: the
blocking lookup, `http.fetch` and `command.run` are gone, and open-url
waits for its lookup in a task. The stall this todo started from cannot
happen that way; the questions below stay open for a gadget whose own
`search` computes for long.

## Context

The open-url WASM port (commits `72615b6`, `286f724`) introduced
the first WASM gadget that uses `LookupMode::Blocking` on a
host import that can take 2+ seconds (network round-trip on
cold cache). The user reports that during the wait, **the
entire result list stays empty**, not just open-url's
contribution, and that subsequent searches also stay empty
even after clearing the query and typing something else.

A tooling-side exploration agent claimed the orchestrator
streams results incrementally (each gadget's results delivered
as it finishes), but also claimed "new catalog results for
fresh query: blocked behind the same gadget instance's mutex
chain." Those two claims are inconsistent. Different gadgets
have separate per-instance mutexes, so a slow open-url
*should not* block calculator/app-launcher/etc.

This investigation is needed before committing to an
architectural fix. The choice between approaches depends on
which symptom is actually happening:

- **If only open-url's row is empty** during the slow window
  while other gadgets render normally for the current query,
  the bug is contained to that one gadget and its mutex.
  Fixing the per-instance queue (option A') is sufficient.
- **If the entire list is empty** during the slow window
  (no gadget's results render until open-url finishes), the
  orchestrator has a "wait for all gadgets" gate or shared
  rendering lock somewhere, and the architectural problem is
  bigger than per-gadget mutex queues.

## Concrete questions to answer

1. **Result streaming reality.** In `crates/torchsnap-gadget-host/src/lib.rs`
   (`GadgetHost::search`), the catalog batch goes out first and every query
   gadget runs as one task of a `JoinSet` (`spawn_blocking`); each response
   is forwarded to the `ResultSink` as its task finishes. Confirm with a
   trace that nothing waits for the slowest task before the earlier
   results are sent.

2. **Catalog vs. query path.** The catalog batch is sent before the query
   gadgets are started. Check that a slow query gadget cannot delay it, and
   that `search_catalogs_static` (all catalogs in one `spawn_blocking`) is
   not itself slowed by a gadget that holds a mutex.

3. **Frontend reception (answered by the rewrite).** The GPUI launcher
   (`crates/torchsnap-app/src/windows/launcher/mod.rs`, `apply_message`)
   merges each `SearchMessage::Results` into the list per source as it
   arrives (`apply_batch`), with no completion gate. The React `useSearch`
   buffer this question was about is gone. What remains is to check that
   the launcher does not wait for `Done` before painting.

4. **Empirical reproduction.** Reproduce the empty-list symptom in the
   running GPUI app with logs or instrumentation. Type `google.de` cold,
   and observe what other gadgets return. Tail the log (dev console) for
   gadget completion timestamps. Does calculator (for `=2+2`) or
   app-launcher (for any partial app name) produce visible results during
   the open-url slow window?

5. **Search-result-message ordering.** Look for any `SearchMessage`
   variants that are sent only on completion of all gadgets. The sink
   pattern matters.

6. **The per-instance mutex.** `WasmGadgetInstance` holds `Mutex<Store>`
   (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`) during a call,
   and `newest_search` (the same file) with `search_order` in
   `crates/torchsnap-gadget-host/src/lib.rs` makes a search that is not the
   latest return early once it gets the lock. Check what a second keystroke
   does while the first still holds the lock.

## Why this matters for the architectural fix

The per-instance mutex queue fix (option A') works perfectly
when the only victim is the slow gadget's own row. If the
fix's premise, that other gadgets can render concurrently
because they don't share the slow gadget's mutex, is
wrong, then A' addresses the wasted-compute symptom but
not the user-visible "list stays empty" symptom. A different
or additional fix would be needed.

This investigation should complete BEFORE implementing A',
so we know whether A' is sufficient or merely a partial
patch.

## References

- `crates/torchsnap-gadget-host/src/lib.rs`, `GadgetHost::search`: the orchestrator's search dispatch and its per-gadget `spawn_blocking` calls.
- `crates/torchsnap-gadget-runtime/src/runtime/instance.rs`: the per-instance mutex and `newest_search`.
- `crates/torchsnap-app/src/windows/launcher/mod.rs`, `apply_message`, and `apply_batch` in `crates/torchsnap-app/src/windows/launcher/results.rs`: how the GPUI launcher takes results.
- Conversation: open-url WASM port commits `72615b6`, `286f724`
