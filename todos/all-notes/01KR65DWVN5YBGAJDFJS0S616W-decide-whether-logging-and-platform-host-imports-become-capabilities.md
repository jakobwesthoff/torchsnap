---
title: "Decide whether logging and platform host imports become capabilities"
kind: investigation
component: gadget-host
---
# Decide whether logging and platform host imports become capabilities

The WASM bridge exposes `logging` and `platform` host imports that have no cap types in `caps/`. Whether they should become caps, as part of the unified capability system, is the open question.

## Context

The WASM bridge exposes `logging` and `platform` host imports
(`crates/torchsnap-gadget-runtime/src/runtime/host/logging.rs`, `crates/torchsnap-gadget-runtime/src/runtime/host/platform.rs`) that
currently have no corresponding cap types in `caps/`. They are WASM-only
host imports without native gadget equivalents.

As part of the unified capability system, evaluate whether these should
become proper cap types:

- **Logging**: structured log output. Currently WASM-only (`LogLevel`
  and fields; spans are gone since ADR 0084). Native gadgets use the
  `log` crate (`log::warn!` in `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`), which
  reaches the log file but not the console's per-gadget records. A
  `LoggingCap` could give native gadgets the same records a WASM gadget
  writes.
- **Platform**: `current_os()` and `current_arch()`. Stateless compile-time
  constants. May not warrant a cap. It could stay as a bridge-only concern.

## TODO

- Decide whether `LoggingCap` adds value for native gadgets or is
  unnecessary abstraction
- Decide whether `PlatformCap` is worth extracting or should remain
  bridge-only (stateless, no permission surface, no runtime state)
- If yes, create cap types in `caps/` and migrate the bridge

Checked on R3's branch `rw-r3async` (2026-11-20): both imports are still
bridge-only (`crates/torchsnap-gadget-runtime/src/runtime/host/logging.rs`, `crates/torchsnap-gadget-runtime/src/runtime/host/platform.rs`),
now in the `torchsnap:host` package; the interface gate lists them as
ungated.
