---
title: "Delete the unused wasm log system"
kind: refactor
component: gadget-host
origin: review
tags: [gpui-rewrite]
---
# Delete the unused wasm log system

`crates/torchsnap-core/src/wasm/logging/` (spans, channel, mod, storage;
544 production lines, 2026-11-24) is the async log channel, ring buffer
and span registry of the Tauri era. Nothing reads its stream any more:
`LoggingSystem::start` runs in `crates/torchsnap-app/src/adapters/core.rs`
(`start`, about line 334) and is only held as `_logging`, and `rg` finds
no caller of its sender, span registry or ring buffer. Found by the
code size review of 2026-11-24; Jakob: "dann weg mit dem alten Logging".

## Goal

- Reduce `LogContext` to the `console::Log` it carries; its users are
  `gadget_loader.rs` (around lines 147 and 400 to 458),
  `wasm/runtime/engine.rs` (around line 202),
  `wasm/runtime/cached_component.rs` (around line 38) and the tests that
  call `LogContext::test_context`.
- Drop `LoggingSystem::start` and the `_logging` field in
  `adapters/core.rs`, its entry in `crates/torchsnap-app/clippy.toml`,
  and any example that starts it.
- Delete `wasm/logging/`.

The console log (`console::Log`) is the log that stays; behaviour does
not change. Mechanical refactor: `cargo check` and clippy per commit,
the touched crates' tests at the end, full gates before the merge.

Full report: the wasm size review attached to the plan todo
(`size-review-wasm-2026-11-24.md`).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
