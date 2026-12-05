---
title: "The panic hook reports recovered panics as crashes and overwrites the real one"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, error-handling, logging]
---
# The panic hook reports recovered panics as crashes and overwrites the real one

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-3, at `542da996`). The panic hook writes `crash.log` for every panic, including the many that core catches on purpose and survives. A recovered panic is reported as "Torchsnap crashed" and replaces the report of a crash that really ended the process.

## Problem

`crates/torchsnap-app/src/crash.rs`, `install` (around lines 101-114), sets a process-wide hook that always calls `write_report`, which replaces `<data>/crash.log` ("one report for the last crash", around 94-97). The hook runs before unwinding, also inside `catch_unwind`. Core recovers panics deliberately at 9 `catch_unwind` sites (for example `gadget_host.rs` around 295, `settings/dispatch.rs` around 102, `settings/coalescing_dispatcher.rs` around 535, `storage/sql_storage.rs` around 954, `gadgets/app_launcher.rs` around 154); `bridge::call` maps a panicked job to `BridgeError::TaskFailed` (`main_thread.rs`, around 41-44); tokio catches panics in its tasks. The console adapter then shows "Torchsnap crashed on <date>. The report is in …" for the newest `crash.log` (`adapters/console.rs`, around 48-80 and 164-178). Read in the code (2026-11-17).

Which panics end the process:

- the main thread (GPUI callbacks across AppKit FFI abort);
- GPUI background executor threads: gpui_apple's `extern "C" fn trampoline` (Zed `faf8f0b6`, `crates/gpui_apple/src/dispatcher.rs` around 192-200) runs `runnable.run()` with no catch, so a panic aborts (see the favicon todo filed in the same review);
- tokio workers, the blocking pool and plain std threads survive (a plain std thread dies alone, which is still worth a report).

## Impact

A native gadget that panics in its settings handler produces a console error "Torchsnap crashed" while the app runs on. A real crash at 10:00, a relaunch, a caught panic at 10:01: the backtrace of the crash that killed the process is gone before anyone opens the console.

## Suggested fix

- The hook writes `crash.log` unless the panicking thread is a tokio runtime thread. Discriminate by thread name: the app's runtime names workers and blocking pool `torchsnap-core` (`adapters/core.rs`, around 186), core's lazy fallback runtime `torchsnap-default-runtime` (core `runtime.rs`, around 44), and core's `settings-dispatch` std thread (`settings/dispatch.rs`, around 45), which catches its panics too. Keep the names in one constant beside the builders so a rename shows up in review. Unknown threads write.
- The hook keeps the last recovered panic's message in memory (`Mutex<Option<String>>`) and adds it to a later report: a background panic often returns as a main-thread panic on a poisoned lock's `expect`, and the report should show the root cause.
- crash.rs's doc states the three classes above, so the rule has its reason beside it.

## Test

Hook installed into a temp dir: a recovered panic on a thread named like a runtime worker writes no `crash.log` (fails today); a `crash.log` from a main-thread panic survives a later recovered panic and carries that panic's message.
