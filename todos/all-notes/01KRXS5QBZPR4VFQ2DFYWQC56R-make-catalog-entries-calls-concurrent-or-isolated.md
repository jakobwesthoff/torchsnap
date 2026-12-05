---
title: "Make catalog entries() calls concurrent or isolated"
kind: improvement
component: gadget-host
tags: [performance, concurrency]
---
# Make catalog entries() calls concurrent or isolated

`entries()` calls for all catalog gadgets currently run sequentially inside a
single `spawn_blocking` task in `gadget_host.rs` (`GadgetHost::search_catalogs_static`). A single slow `entries()` implementation delays the entire
catalog batch for every gadget.

This is acceptable while all gadgets are bundled and trusted, but becomes a
serious problem once third-party gadgets are allowed. A malicious or poorly
written gadget could stall the entire catalog pipeline on every keystroke.

## Where it stands (2026-11-20)

- Step R3 of the GPUI rewrite (branch `rw-r3async`) took the worst case
  away for WASM gadgets: `WasmGadgetBridge::entries` answers the last good
  list (`last_entries`) without a guest call while the gadget's lane has
  run a call longer than 250 ms, so a gadget stuck in a call no longer
  stalls the batch. A gadget whose own `entries()` is slow still does.
- Step R4 ("Let gadgets publish their catalog entries instead of the host
  asking per keystroke") removes the guest call per keystroke for WASM
  gadgets: they publish their catalog and the host matches it, so this
  todo's problem is gone for them once R4 lands, and the R4 todo links
  this one. What would remain are the native gadgets' `entries()` (system
  commands, system preferences, clipboard), which are host code. Close
  this todo with R4 unless a native catalog turns out slow.

## Required change

Move `entries()` calls to the same concurrent `JoinSet::spawn_blocking` pattern
used for `search()` calls, so each gadget's catalog entries are dispatched
independently. A slow gadget should only delay its own catalog results, not
block other gadgets.

## Considerations

- The catalog results are currently sent as a single merged batch. Concurrent
  calls would require either waiting for all to finish (defeating the purpose)
  or streaming partial catalog batches as they arrive (matching how query
  results already work).
- A per-gadget timeout on `entries()` would add a safety net regardless of
  concurrency.
- The launcher's catalog merge may need adjustment if catalog results
  arrive per-gadget rather than as one batch.
