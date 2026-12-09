---
title: "Switch the wasmtime engine to the pooling allocator"
kind: improvement
component: gadget-host
status: needs-discussion
impact: low
tags: [memory]
---
# Switch the wasmtime engine to the pooling allocator

The WASM runtime's default allocator gives every gadget instance its own linear memory, VMContext, trampolines and resource tables, and frees them back to the OS on disable. With seven or more gadgets, that per-instance overhead and heap fragmentation add up. Configuring wasmtime's pooling allocator would reuse instance slots and bound guest memory, but the payoff is smaller from the current idle baseline.

**An option, not a plan.** Besides its saving, this change has downsides, so it is never simply done: it needs the saving weighed against its costs and a discussion with Jakob first (Jakob, 2026-12-06).

## Problem

Each `WasmGadgetInstance` allocates its own linear memory, VMContext,
trampolines, and resource tables via the default on-demand allocator. With 7+
gadgets, the per-instance overhead and heap fragmentation adds up. The default
allocator makes no attempt to reuse memory across disable/re-enable cycles:
every `instantiate()` allocates fresh, and `disable()` frees everything back to
the OS (which may or may not actually reclaim it due to allocator fragmentation).

After the Winch + compile cache changes (ADR 0017, `CachedComponent`; the
engine compiles with Cranelift in the compile helper since ADR 73 and 74), the
`torchsnap` process idle RSS is ~52 MB, only ~7 MB above the pre-WASM
baseline. The remaining overhead is primarily per-instance Store allocations,
not compiled code. The pooling allocator would reduce this further but the
payoff is smaller from this baseline.

## Goal

Switch to wasmtime's `PoolingAllocationConfig` to pre-allocate a fixed pool of
instance slots with bounded linear memory. This reduces per-instance overhead,
eliminates fragmentation across enable/disable cycles, and puts an upper bound
on total guest memory consumption.

## Design

### Configuration

Add `PoolingAllocationConfig` to the engine configuration. The engine's configuration is `engine_config()` in `crates/torchsnap-helper-compile/src/lib.rs`, which the app's `WasmRuntime` (`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`, `with_limits`) and the compile helper both use (ADR 73). A knob that moves the engine hash goes there, so the app's and the helper's hashes stay identical; `the_runtime_reports_the_hash_of_the_shared_engine_config` in `runtime/engine_tests.rs` fails otherwise.
The allocation strategy matters only where instances are created, the app;
whether it moves the engine hash decides whether it goes into
`engine_config()` or into `WasmRuntime::with_limits` on top of it. Key
parameters to tune:

```rust
let mut pool = PoolingAllocationConfig::default();
pool.total_component_instances(32);
pool.max_component_instance_size(1 << 20);  // 1 MiB VMContext per instance
pool.total_memories(32);
pool.max_memory_size(16 << 20);             // 16 MiB linear memory cap
pool.memory_pages(256);                     // 256 × 64 KiB = 16 MiB
pool.total_tables(32);
pool.table_elements(10_000);
```

The exact numbers need empirical tuning against the current gadget set.
They also have to agree with the per-store memory budget step U2 added
(`GuestLimiter` and `memory_bytes`, 256 MiB by default, in
`crates/torchsnap-gadget-runtime/src/runtime/limits.rs`, ADR 0045): a pool
whose `max_memory_size` is below the budget refuses growth the limiter
would allow, and the bounds tests (`crates/torchsnap-gadget-runtime/src/runtime/bounds_tests.rs`) pin
the limiter's numbers.

### Impact on existing code

- `WasmRuntime::instantiate()`: no changes needed. `Store::new()` and the
  generated bindings' instantiation automatically use the pooling allocator
  when configured on the `Engine`.
- `WasmGadgetBridge::disable_by()`: dropping the `Store` returns the instance
  slot to the pool instead of freeing to the OS. Re-enabling reuses a slot.
  A store left behind by a call that ignored the cut (R3, ADR 0044) keeps its
  slot until that call ends.
- The pooling allocator uses `mmap` + `mprotect` to reserve virtual address
  space up front. On macOS this is cheap (virtual != physical).

### Failure mode

If all pool slots are exhausted, `instantiate()` returns an error. The pool
size (32) should be well above the current gadget count (7 built-in + WASM).

## Key files

- `crates/torchsnap-helper-compile/src/lib.rs`: `engine_config()`, and
  `crates/torchsnap-gadget-runtime/src/runtime/engine.rs`: `WasmRuntime::with_limits`,
  which builds the app's engine from it.
- `crates/torchsnap-gadget-runtime/Cargo.toml`: wasmtime 51 is built with
  `default-features = false` and only `async`, `component-model` and `winch`, so the
  `pooling-allocator` feature (a default feature of wasmtime) is off and has to
  be added; checked on R3's branch `rw-r3async` (2026-11-20).

## Tests

- Existing integration tests should pass unchanged (pooling is transparent).
- Add a stress test: instantiate and drop N instances sequentially, verify RSS
  stays bounded.
- Add a test that exceeds the pool limit and verify the error is actionable.
- Measure RSS before/after with the benchmark script.

## Priority

Low: the compile cache already brought idle RSS to ~52 MB (~7 MB above
pre-WASM baseline). This optimization targets per-instance allocation
overhead, which is a smaller contribution at this point.
