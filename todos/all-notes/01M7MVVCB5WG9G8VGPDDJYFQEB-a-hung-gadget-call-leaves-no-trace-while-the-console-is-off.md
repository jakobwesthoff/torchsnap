---
title: "A hung gadget call leaves no trace while the console is off"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, logging]
---
# A hung gadget call leaves no trace while the console is off

Found on 2026-11-17 by a reviewer (finding O14) of the rw-logfile plan, checked by the lead in the code at gpui-rewrite 0c4a1380. With the developer console off, `Log::op` returns an inert `Operation` (`crates/torchsnap-core/src/console/log.rs` around lines 86-92) and the collector tracks no open operation, so the watchdog (`collector.rs` around line 59 and 540, started in `console/start.rs:40`) never writes its "is still running after N s" warning. In a release build with the console off, which is the default, a gadget call that hangs leaves nothing in `torchsnap.log`, the case the release log file exists for (ADR 0091).

## Suggested fix

Track open operations (bounded, the collector's existing limit of 256) also while a file mirror is set, so the watchdog runs and its warning reaches the file through the host mirror that rw-logfile adds (ADR 0101). The operation's other fields stay console-only.

## Test

With the console off and a file mirror set, an operation left open past the watchdog's limit produces one "still running" line in the mirror; with no mirror and the console off, nothing is tracked.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
