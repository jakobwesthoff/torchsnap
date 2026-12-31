---
title: "Run the gadget SQL and compile helpers on Windows"
kind: feature
component: gadget-host
horizon: someday
origin: discussion
tags: [windows]
---
# Run the gadget SQL and compile helpers on Windows

Helper work, such as compiling a gadget's component, runs in helper processes of one generic kind (ADR 0063). The compile helper is `crates/torchsnap-helper-compile`; `packaging/helpers.toml` lists the helpers. Windows needs a look at what each assumes about Unix.

## What is known

- The plan of [Run gadget SQL in a helper process so a statement can be stopped for good](01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md) makes the client `cfg(unix)` and has `GuestDatabase::open` answer "gadget SQL needs a Unix host" on other targets. Without a Windows client, no gadget has SQL there.
- `crates/torchsnap-gadget-runtime/src/runtime/compiler.rs` names a helper's exit by signal on Unix only (`status`).
- `crates/torchsnap-gadget-runtime/tests/trap_handler_signals.rs` tests a macOS wasmtime trap handler. How wasmtime's trap handling behaves on Windows is not looked at.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
