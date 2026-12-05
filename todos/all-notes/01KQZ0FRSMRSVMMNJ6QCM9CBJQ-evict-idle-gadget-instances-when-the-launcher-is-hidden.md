---
title: "Evict idle gadget instances when the launcher is hidden"
kind: improvement
component: gadget-host
status: needs-discussion
impact: low
tags: [memory]
---
# Evict idle gadget instances when the launcher is hidden

Enabled gadgets keep their WASM instances (Store, linear memory, resource tables) even when the launcher is hidden and no query runs. Dropping those instances while idle would reclaim that memory. They would be re-instantiated on demand when the launcher is shown, at a small latency cost on show.

## Problem

All enabled gadgets hold live `WasmGadgetInstance`s (Store + linear memory +
resource tables) permanently, even when the launcher is hidden and no queries
are running. After the Winch + compile cache changes, idle RSS is ~52 MB. The
Store overhead is a smaller contributor now, but dropping instances when idle
would reclaim it entirely.

## Current state

`CachedComponent.release()` already exists and is called on `disable()`. The
compiled component is dropped from memory while the disk cache is retained.
What's missing is instance-level eviction: dropping the `Store` + linear memory
when the launcher is hidden, without fully disabling the gadget.

The bridge already calls `release()` on the compiled component during
`disable()`. The instance eviction todo is about a lighter-weight operation:
drop the Store but keep the gadget logically enabled (settings, frecency, SQL
config, scheduler state all survive on the bridge).

## Goal

Drop WASM instances when the launcher is dismissed and re-instantiate on demand
when the launcher is shown. Re-instantiation is cheap (1 to 5 ms per gadget)
since `CachedComponent.acquire()` re-deserializes from the cache file and
`WasmRuntime::instantiate()` is just linker + Store construction.

## What changed with the async runtime (2026-11-20)

The design below this todo first carried predates steps R1 and R3 of
the GPUI rewrite's gadget rebuild (R3 on branch `rw-r3async`). Since
then an instance holds more than the store:

- the gadget's own state: R1's SDK keeps the gadget's model in guest
  memory (`Gadget` trait in `gadgets/gadget-sdk/src/gadget.rs`), and R3's
  executor keeps its tasks there (`gadgets/gadget-sdk/src/executor.rs`);
- the requests it started (`RequestTable`, one per instance,
  `wasm/runtime/requests.rs`) and the timers it subscribed to
  (`wasm/timer_set.rs`);
- the lane its events queue on (`wasm/runtime/lane.rs`), held until the
  first `update` after `describe` (`InstanceSlot` in `wasm/bridge.rs`).

Dropping the store therefore loses the model, cancels the gadget's
requests and stops its timers. A re-created instance is a fresh start
(`start`, `describe`, a first `update`), not a resume; the old
`set_settings`/`set_frecency`/... setters this todo named are gone (the
capabilities arrive through `ProvisionedCaps` at instantiation). The
only gadgets that could be evicted without a visible change are those
that hold no model state worth keeping and have no task, request or
timer outstanding, and the host cannot tell the first from outside.

## Open question for Jakob

Is idle eviction still wanted? Options: drop it (the saving was put at
5 to 7 MB across all gadgets); evict only gadgets that opt in through
the manifest or the SDK and accept a fresh start; or evict only
gadgets with nothing outstanding and document that their in-memory
state is lost on hide.

## Key files

- `crates/torchsnap-core/src/wasm/bridge.rs`: `ensure_instance`,
  `release_component`, `disable_by` (the teardown an eviction would
  share).
- `crates/torchsnap-core/src/gadget_host.rs`: a host method to evict
  WASM instances.
- `crates/torchsnap-app/src/windows/launcher/session.rs` (`dismiss`):
  where the launcher's dismiss would call it.

## Priority

Low: idle RSS is already ~52 MB after the compile cache (the number
predates the GPUI rewrite). This would reclaim the remaining
per-instance Store overhead (~5 to 7 MB across all gadgets), trading a
fresh start on launcher show for lower idle memory.
