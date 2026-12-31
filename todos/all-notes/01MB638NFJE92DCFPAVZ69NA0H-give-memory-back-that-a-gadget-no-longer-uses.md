---
title: "Give memory back that a gadget no longer uses"
kind: investigation
component: gadget-host
horizon: someday
origin: discussion
tags: [memory]
---
# Give memory back that a gadget no longer uses

After a large task a gadget keeps all the memory it needed for it, until Torchsnap ends or the gadget is turned off. This todo collects the ways to give that memory back to the system, for the day a gadget holds much of it.

## Why the memory stays

The memory of a WebAssembly program can only grow. What a gadget frees goes back to its own allocator, which uses it again but cannot return it. Checked on 2026-12-31:

- The WebAssembly proposal "memory control" has an instruction `memory.discard` for this. The proposal is in phase 1, and Wasmtime lists it as not implemented (<https://github.com/bytecodealliance/wasmtime/issues/9467>).
- An open pull request adds `Memory::discard` to Wasmtime, with which the host could empty pages from outside (<https://github.com/bytecodealliance/wasmtime/issues/9572>).

Today there is little to gain. On 2026-12-05 each gadget that ships with Torchsnap had 1.1 to 2.1 MB of such memory after its start.

## Two ways

**Start the gadget again while it is idle.** A new instance starts with fresh memory. The restart after a crash exists already (ADR 115). A restart for memory would come once the gadget has grown past a threshold and nothing runs in it: no open view, no task.

- What the gadget keeps only in memory is lost.
- The host has to be sure that the gadget is idle.
- This works today, without changes in Wasmtime.

**Discard empty pages.** The gadget keeps running and loses nothing. It needs `Memory::discard` in a release of Wasmtime, and the gadget has to tell the host which pages are empty. Rust's allocator for WebAssembly does not offer that.

## Decisions

- 2026-12-31, Jakob: wait and measure first. Neither way is built until a gadget holds much memory in daily use.

## Relations

- Relates to: [Let a gadget ask for more than 256 MiB of memory in its manifest](01MB638N3F9ZYBZMRPXY4TAMEA-let-a-gadget-ask-for-more-than-256-mib-of-memory-in-its-manifest.md), as a higher limit leaves more behind

## Revisit when

A gadget holds more than 64 MiB for long in daily use, or a release of Wasmtime has `Memory::discard`.
