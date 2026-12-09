# 74. Compile gadgets with Cranelift

Date: 2026-12-09

## Status

Accepted

Amends [17. Compile gadgets with Winch into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-winch-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

## Context

ADR 17 chose Winch to keep the app's memory low. Measured on 2026-12-08
with all bundled gadgets, without the app (the core headless and the view
bench), five runs each, Winch against Cranelift:

| | Winch | Cranelift |
| --- | --- | --- |
| Mac, warm idle `phys_footprint` | 22.0 MB | 21.8 MB |
| Mac, cold start peak | 114 MB | 201 MB |
| Mac, cold idle afterwards | 75 MB | 86 MB |
| Mac, compile of all gadgets | 0.23 s | 1.05 s |
| Mac, emoji view call for `:k` | 4.5 ms | 3.0 ms |
| Mac, all `.cwasm` files | 26 MB | 16 MB |
| Linux, warm idle resident memory | 61 MB | 59 MB |
| Linux, cold resident memory | 198 MB | 224 MB |
| Linux, compile of all gadgets | 0.5 s | 2.8 s |

On Linux the `:k` call was 1.27 times faster with Cranelift; back to back
on the Mac, 2.1 to 2.4 times. Since ADR 73 the compile runs in the
compile helper, which ends after each compile, so the compiler's peak is
the helper's, not the app's.

## Decision

**Cranelift is the compiler.** `engine_config()` in
`torchsnap-helper-compile`, the configuration of the app and the compile
helper, sets `Strategy::Cranelift`, and both crates build wasmtime with
its `cranelift` feature and without `winch`. The configuration still
turns on the wide-arithmetic proposal, which the 0.16.0 release promised
to gadgets.

## Consequences

- The engine hash changes, so every cached `.cwasm` of a Winch build
  misses the cache and its gadget compiles once more.
- wasmtime's default proposals for Cranelift are those of Wasm 3.0 and
  wide arithmetic; for Winch they were those of Wasm 2.0.
- Each compile takes longer and needs more memory, in the compile helper.
