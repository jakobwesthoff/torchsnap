---
title: "Update wasmtime to 52 with wasmparser and wit-parser 0.264"
kind: refactor
component: gadget-host
status: blocked
origin: upstream
tags: [dependencies]
---
# Update wasmtime to 52 with wasmparser and wit-parser 0.264

The dependency survey of 2026-12-09 found wasmtime at 51.0.x. Release 52 is only available as 52.0.0-rc.1 (2026-12-05). The update moves wasmtime, wasmtime-wasi and wasmtime-wasi-io to 52 together with `wasmparser` and `wit-parser`, which are pinned `=0.263.0` to match wasmtime 51 (51 depends on `wasmparser ^0.263`, 52 depends on `^0.264`). The gadget workspace lock already resolves 0.264.0 through wit-bindgen 0.64.

Not compiled yet. The survey read the release notes of 52.0.0-rc.1 and ran `rg` over our code.

## Where it lands

- `crates/torchsnap-gadget-runtime/Cargo.toml`: `wasmtime` and `wasmtime-wasi` (`51.0`), `wit-parser = "=0.263.0"`, `wasmparser = "=0.263.0"`.
- `crates/torchsnap-helper-compile/Cargo.toml`: `wasmtime` (`51.0`, features `async`, `component-model`, `winch`, no default features). It and the gadget runtime must keep identical features.
- `crates/torchsnap-gadget-host/Cargo.toml`: `wit-parser = "=0.263.0"`.
- The tests that use the parsers: `interface_gate_tests.rs` and the `api_compatibility` tests.

## Breaking changes in 52.0.0-rc.1

- The Pulley backend is no longer enabled implicitly on all platforms. Enable it explicitly if anything relies on it. The `helper-impl` work (below) adds `pulley-interpreter` to wasmtime through its Cranelift switch.
- `Linker::resource_concurrent` is removed. `rg` finds no use in our code.
- GC `Val` and `Ref` use `MaybeRooted<T>`.
- The breakpoint API changed.
- wasi-nn is deprecated, and the `map<K,V>` component type becomes available by default.
- It needs cranelift 0.139, wasmparser 0.264 and wit-parser 0.264. The MSRV is 1.98, below our toolchain 1.100.0.

## Engine hash and the compile helper

Precompiled artifacts are tied to the wasmtime version, so the update recompiles every gadget once. The 52 release notes also say that `.cwasm` compatibility across patch releases is no longer promised, so each later patch update does the same. `engine_config()` in `crates/torchsnap-helper-compile/src/lib.rs` must stay the single place for engine settings, so the runtime and the helper cannot drift apart when 52 changes defaults such as Pulley.

## Done when

wasmtime, wasmtime-wasi and wasmtime-wasi-io on 52.0.0 final, `wasmparser` and `wit-parser` on 0.264 in every manifest that pins them, the gadget runtime and the compile helper on identical wasmtime features with the engine settings still in `engine_config()`, all gates and `just test-gadgets` green, licences of the landed versions checked.

## Relations

- Blocked by: the wasmtime 52.0.0 final release (only 52.0.0-rc.1 exists, from 2026-12-05)
- Blocked by: the helper-process work landing on main. Its todo, "Measure a first start with the compile helper and Cranelift" (ULID 01M9BVHF8M4AX95MZV53RMFETP), is only on the branch `helper-impl` right now. That branch switches Winch to Cranelift in the same manifests, so a 52 update before it lands would conflict with it in `Cargo.lock` and in the wasmtime features.
