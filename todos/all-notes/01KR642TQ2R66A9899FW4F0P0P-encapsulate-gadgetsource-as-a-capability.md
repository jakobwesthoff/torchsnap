---
title: "Encapsulate GadgetSource as a capability"
kind: refactor
component: gadget-host
horizon: someday
---
# Encapsulate GadgetSource as a capability

`GadgetSource`, which loads assets from gadget archives, is a WASM-only concept in the bridge internals. Routing it through `ProvisionedCaps` belongs to the unified capability permission system, but nothing asks for it: every gadget is a WASM gadget and reads its files through the bridge.

## Context

`GadgetSource` (asset loading from gadget archives) is a WASM-only concept
living in the WASM bridge internals (`crates/torchsnap-gadget-services/src/gadget_source/source.rs`).

`PathContext` (platform path resolution for manifest permission variables like
`${home}`, `${xdg-config}`) has already been implemented as `PathResolverCap`
in `crates/torchsnap-gadget-services/src/caps/path_resolver.rs`, wrapping `GadgetPaths`, and is
already wired into `ProvisionedCaps` and the `paths::resolve` host import.

As part of the unified capability permission system (see Relations),
all resources a gadget receives should flow through `ProvisionedCaps`.
Nothing asks for a `GadgetSourceCap` today, as no native gadget is left.

## TODO

- Define `GadgetSourceCap` type in `crates/torchsnap-gadget-services/src/caps/`
- Integrate it into `ProvisionedCaps`
- Migrate the WASM bridge to consume it from `ProvisionedCaps` instead of
  holding it directly (the bridge sets `GadgetState.gadget_source` in
  `crates/torchsnap-gadget-runtime/src/runtime/state.rs` at enable and clears
  it in `clear_caps`; checked on 2026-11-20)

## Revisit when

The unified capability system is taken up, or something besides the WASM bridge needs a gadget's files.
