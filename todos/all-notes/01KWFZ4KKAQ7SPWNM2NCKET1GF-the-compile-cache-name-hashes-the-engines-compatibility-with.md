---
title: "The compile cache name hashes the engine's compatibility with DefaultHasher"
kind: refactor
component: gadget-host
horizon: someday
---
# The compile cache name hashes the engine's compatibility with DefaultHasher

The engine half of a compiled component's cache name,
`<blake3(wasm)>.<engine hex>.cwasm`, comes from feeding wasmtime's
`precompile_compatibility_hash` into `std::collections::hash_map::DefaultHasher`
(`precompile_compatibility_hex` in
`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`). Rust does not
promise that `DefaultHasher`'s output stays the same across releases.

## Impact

None that a user notices: a toolchain bump that changes the output names
every cache file anew, so each gadget compiles once more after the update
that ships it. The failure direction is safe.

## Suggested fix

Hash with a hasher whose output is fixed, such as a `std::hash::Hasher`
over `blake3::Hasher`, when the code that names the cache changes anyway.

## Revisit when

The engine hash code changes for another reason, such as the move of the
engine configuration into the compile helper.
