---
title: "Decide whether the platform host import becomes a capability"
kind: investigation
component: gadget-host
---
# Decide whether the platform host import becomes a capability

The WASM bridge exposes a `platform` host import that has no cap type in `caps/`. Whether it should become a cap, as part of the unified capability system, is the open question. Logging needs no cap, since a WASM gadget has its own `logging` import.

## Context

The import (`crates/torchsnap-gadget-runtime/src/runtime/host/platform.rs`) answers `current_os()` and `current_arch()`. These are stateless compile-time constants, so it could stay a concern of the bridge alone: there is no permission surface and no runtime state.

Checked on 2026-11-20: the import is bridge-only, in the `torchsnap:host` package, and the interface gate lists it as ungated.

## TODO

- Decide whether `PlatformCap` is worth extracting or should remain bridge-only
- If it is, create the cap type in `caps/` and migrate the bridge
