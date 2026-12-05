---
title: "Gadget warn and error records do not reach the log file"
kind: improvement
component: backend
tags: [logging]
---
# Gadget warn and error records do not reach the log file

A release build of the GPUI app writes the warn and error records of the host crates to `~/Library/Logs/Torchsnap/torchsnap.log` (ADR 0091). Records a gadget writes through the WIT import `logging.log` do not: they go through core's `Collector::record_guest`, not through the `log` crate, and the collector holds nothing while the developer console is off. A gadget that fails in the field therefore leaves no trace, although its host-side failures (load, start, update download) do.

## Problem

The logger's file path hangs on `crates/torchsnap-app/src/log.rs` and sees only `log` macro records. `crates/torchsnap-core/src/console/collector.rs` mirrors guest records to stderr in debug builds (`stderr_mirror`) and is otherwise silent with the console off. Core knows nothing of the file.

## Suggested fix

Give the collector a second mirror next to the stderr one, a callback that takes guest records from `warn` up and formats them as `gadget:<id>` lines like the stderr mirror. The app installs a callback that queues them on the log file's writer. Tests: with the console off a guest warn reaches the file, a guest info does not, and nothing is collected.

The original complaint of this todo, host errors going only to `eprintln!`, is done: ADR 0084 routes host records through the `log` crate and ADR 0091 writes warn and error records to the file in release builds.
