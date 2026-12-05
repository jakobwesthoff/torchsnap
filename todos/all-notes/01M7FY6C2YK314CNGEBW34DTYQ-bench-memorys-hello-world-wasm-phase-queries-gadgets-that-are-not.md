---
title: "bench-memory's hello-world-wasm phase queries gadgets that are not bundled"
kind: bug
component: project
origin: implementation
tags: [tooling, memory]
---
# bench-memory's hello-world-wasm phase queries gadgets that are not bundled

Found on 2026-11-15 during the memory benchmarks of the GPUI launcher
experiment. The scenario in `tools/bench-memory` has a phase "HelloWorld
WASM search" that queries `uni` and `able`, but `hello-world` is not
listed in `gadgets/bundled.toml`, so a release bundle never loads it and
the phase measures a plain search.

## Problem

Read in the script and in `gadgets/bundled.toml` on 2026-11-15: the
phase sends `query {"text":"uni"}` and `query {"text":"able"}` and labels
its snapshots `query: uni`, `query: able` and "after hello-world-wasm
search dismiss". Release builds ship only the gadgets in
`bundled.toml` (ADR 0035).

## Impact

The report suggests a WASM gadget was exercised when none was. Readers
of `memory-benchmark.log` compare phases that do not mean what their
labels say.

## Suggested fix

Point the phase at a bundled WASM gadget with list results (for example
`emoji-picker` or `bangs`), or rename the phase to what it measures.
