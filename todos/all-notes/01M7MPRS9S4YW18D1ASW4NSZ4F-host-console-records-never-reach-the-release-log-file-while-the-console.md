---
title: "Host console records never reach the release log file while the console is off"
kind: bug
component: backend
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, logging, error-handling]
---
# Host console records never reach the release log file while the console is off

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O3-4, at `542da996`). Host records written through core's `console::Log` API (`Log::write`, `Operation::fail`) never reach the release log file of ADR 0091. With the developer console off, which is the default, every gadget-host error recorded that way disappears, among them the trap backtrace that Jakob decided goes "only to the log".

## Problem

`crates/torchsnap-core/src/console/log.rs`: `Log::write` returns at once when the collector is off (around lines 72-75); `Log::op` returns an inert `Operation` while it is off (around 86-92), so `op.fail` and `op.field` do nothing. Only `log`-crate records (the app's `Logger`) and guest records (`Collector::record_guest` with its file mirror, `collector.rs` around 390-394) reach the file. Records lost while the console is off:

- the trap chain, written only as `op.field("trap", …)` in `trapped()` (`wasm/runtime/instance.rs`, around 504-520), and the op's fail line;
- ADR 0093's API version mismatch warn, sent through the bridge's `api_mismatch_error` to `console.write`;
- `gadget.compile` failures and the "corrupt compile cache" warn (`cached_component.rs`, around 139-150 and 249-255), failed enables, failed scheduled tasks, and the bridge's "dispatched on disabled gadget" errors.

Jakob's decision of 2026-11-17 10:39 (rewrite logbook): the footer shows the step and the trap cause on one line, "the backtrace goes only to the log". With the console off it goes nowhere. Read in the code (2026-11-17).

## Impact

ADR 0091 exists so that a failure in the field leaves a trace. In a release build with the console off, the footer line is the only trace of a trap, and the log a user attaches to a bug report holds neither the backtrace nor the API mismatch.

## Suggested fix

Give `Collector` a host file mirror beside the guest one. `Log::write` (before the enabled check) and `Operation::fail`/finish at warn and error feed it `<target> [gadget:<id>] <message>` plus selected fields (the trap). `Operation` stays active enough to carry an error end when only the mirror wants it. Apply the same length cap and escaping as the guest mirror (see the related todo). Amend ADR 0091's consequences.

## Test

Core: `Collector::new(false)` with a file mirror; a `Log` for gadget "g" writes a warn and an operation that fails; the mirror saw both lines, the fail line with the error chain. App: with the file logger attached and collection off, the bridge's trapping-execute fixture leaves a line containing "wasm backtrace" in the file.
