---
title: "The main-thread bridge waits on itself off macOS"
kind: bug
component: backend
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, linux, windows]
---
# The main-thread bridge waits on itself off macOS

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-5, at `542da996`). Off macOS `torchsnap_platform::is_main_thread()` always returns false, and `MainThread` uses it as its only main-thread check. On the first non-macOS build every `ask` made on the GPUI foreground blocks the foreground for the full 2 s on itself and then fails with Timeout, instead of failing at once with `OnMainThread` as ADR 0090 promises.

## Problem

`crates/torchsnap-platform/src/lib.rs` (around lines 121-133): `#[cfg(not(target_os = "macos"))] { false }` with a TODO. `MainThread::channel` sets `on_main_thread: torchsnap_platform::is_main_thread` (`crates/torchsnap-app/src/bridge/main_thread.rs`, around 106); `ask`'s guard (around 163-165) is then never taken, and the job is queued to the very thread that waits in `recv_timeout` (around 188). Concrete path: `GpuiHostServices::register_shortcuts`, which core calls on the main thread during start: 2 s frozen start, then every shortcut reported refused. Read in the code (2026-11-17).

## Impact

The bridge's main guarantee (never wait for yourself) rests on a platform stub off macOS; the Linux and Windows ports inherit silent 2 s freezes that look like performance bugs.

## Suggested fix

Make the bridge independent of the platform crate here: `MainThread::start` (which runs inside GPUI's run closure, on the foreground) records `std::thread::current().id()`, and `is_current`/`ask` compare against it. Keep the test override. The platform function then only serves AppKit marker checks.

## Test

Bridge unit test: a `MainThread` built by `start()` inside a GPUI test reports `is_current()` true on the test's foreground and false on a spawned thread, independent of the platform function; `ask` from the foreground returns `OnMainThread` immediately (under 100 ms).

## Relations

- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md), which does not mention this trap
