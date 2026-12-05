---
title: "Surface gadgets that fail to load to the user"
kind: improvement
component: gadget-host
tags: [error-handling]
---
# Surface gadgets that fail to load to the user

When a gadget's compiled code cannot be loaded, the app keeps running without that gadget and tells the user nothing. The gadget load path and the frontend gadget settings are both involved.

## Problem

Observed on 2026-09-22 with the hardened runtime and none or only some of
the ADR 0046 entitlements: every bundled gadget failed to load. The
process stayed alive, control-socket requests were answered, the launcher
opened, but no gadget worked. Only `vmmap` showed it: no gadget `.cwasm`
file was mapped executable (0 of 6, against 6 of 6 without the hardened
runtime).

The path: `CachedComponent::first_acquire` (`cached_component.rs`) fails
to deserialize the cached `.cwasm`, logs "corrupt compile cache,
recompiling" at warn level to the gadget's devtools log, deletes the
file, recompiles, writes a new cache file and loads that, which fails the
same way. In the experiment nothing user-visible appeared, and the gadgets
were simply absent.

Since then, a load failure reaches the host as an `Err` from
`Gadget::enable` (`WasmGadgetBridge::enable` calls `ensure_instance` and
returns its error). The host keeps that error per gadget and shows it under
the gadget's switch in Settings, with a Retry button (ADR 0063, ADR 0064).
That covers the Settings half of the proposal below. The GPUI launcher
shows a notice under the search row naming the gadgets whose enable
failed ("Clipboard failed to start", "2 gadgets failed to start") with
buttons to open the Gadgets settings page and to dismiss it. The wording
of the error is still open, and so are gadgets that never reach `enable`:
the loader (`gadget_loader.rs`) only logs a source that cannot be opened
or a bridge that cannot be built, and no port exposes those failures to
the launcher.

ADR 0046's entitlements fix that cause, but any future load failure
(entitlement change, wasmtime upgrade, disk problem) would be just as
silent in a release build, where nobody reads devtools.

## Proposal

- Show the launcher notice also for gadgets the loader skipped (source
  open or bridge construction failed), which need an accessor on the
  gadgets port next to `enable_failures`.
- Treat "deserialize failed, recompiled, deserialize failed again" as a
  load failure with a clear message instead of a corrupt-cache warning.
- Consider a startup self-check that counts loaded vs enabled gadgets.
