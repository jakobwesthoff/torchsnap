---
title: "Remove the unused span registry from the gadget logging module"
kind: refactor
component: gadget-host
---
# Remove the unused span registry from the gadget logging module

The span registry was reachable from guests and had three gaps: never-ended spans grew a process-wide map without bound, `span-end` had no ownership check, and `parent` could splice a gadget's spans under a foreign span. The guest-reachable part is gone: since commit a95cc1e4 the WIT `logging` interface (today in the `torchsnap:host` package, `gadgets/gadget-sdk/wit/deps/host/host.wit`) has only `enabled` and `log`, with no `span-start` or `span-end`, and `crates/torchsnap-core/src/wasm/runtime/host/logging.rs` writes records through the console collector (`Collector::record_guest`). What remains is dead code.

## Problem

`SpanRegistry` in `crates/torchsnap-core/src/wasm/logging/spans.rs` is still constructed in `wasm/logging/channel.rs` (the `span_registry` field of the log handle and the accessor) and named in the module comment of `wasm/logging/mod.rs`. No guest import reaches it, so the three gaps cannot be triggered. Read in the code, 2026-11-16; unchanged on R3's branch `rw-r3async` (2026-11-20).

## Suggested fix

Delete `spans.rs`, the `span_registry` field and accessor, and the mentions in `mod.rs`, unless host-side spans are planned: ADR 0084 decides what the console shows (flat records), so nothing in the app needs the registry. If it is kept for a later span feature, enforce the three rules before any guest import returns: ownership by source on `end` and parent lookup, a per-source open-span cap, and draining a gadget's spans on disable.
