---
title: "Route gadget stdout and stderr to the host logging pipeline"
kind: feature
component: gadget-host
tags: [logging]
---
# Route gadget stdout and stderr to the host logging pipeline

Gadget WASM components are instantiated with `.inherit_stdout()` and `.inherit_stderr()`, so any `println!` or `eprintln!` in a gadget goes straight to the host terminal. That is convenient during development, but it bypasses the structured log pipeline (the console collector, `Collector::record_guest`, which the console window and the log file read; ADR 0037, ADR 0040). In a bundled app nobody reads the terminal, so the output is lost. Still so at the head of `gpui-rewrite` (2026-12-05), where the `WasiCtxBuilder` block (`engine.rs`, around line 247) carries a `TODO(redirect-gadget-stdout)` comment citing this todo.

There is a second reason since step U2: ADR 0045 lists "a write to a full stdout or stderr pipe" among the things the call ceiling does not shorten. A gadget that prints while the host's stdout is a full pipe blocks its call past the ceiling; a sink of the host's own that never blocks closes that.

## Intent

Replace `WasiCtxBuilder::inherit_stdout()` and `inherit_stderr()` with a sink of the host's own (a `wasmtime-wasi` output stream implementation) that splits the bytes into lines and writes each as a guest record through the gadget's console handle (`GadgetState.console`), attributed to the gadget, with a cap per line and per call so a flood cannot grow memory.

## Location

`crates/torchsnap-gadget-runtime/src/runtime/engine.rs`: `WasmRuntime::instantiate`, the `WasiCtxBuilder` block.

## Considerations

- The WASI stdout sink must be non-blocking from the guest's perspective: it never waits, and drops (with a count) what exceeds its caps.
- The log level can default to `DEBUG` for stdout and `WARN` for stderr.
- `wasmtime-wasi` exposes `pipe()` helpers (for example a memory output pipe) that may serve as the base; not checked against wasmtime 51, the version the runtime builds.
- Remove the TODO comment in `engine.rs` with the change.
- Test: a fixture gadget that prints to stdout and stderr produces a debug and a warn record with its gadget id, and a print of more than the cap is cut.
