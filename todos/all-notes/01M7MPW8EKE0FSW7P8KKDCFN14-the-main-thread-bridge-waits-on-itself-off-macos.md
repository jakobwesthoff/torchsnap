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

## Decisions

- 2026-11-17, Jakob (chat, after asking why thread handling is platform specific at all): split the two questions. "Is this GPUI's foreground thread?" belongs to the bridge and is answered by a thread id that each `MainThread` records; "is this the AppKit main thread?" stays in the platform crate as a macOS-only check. No generalized function with one process-wide id: `cargo test` runs tests on several threads and every `#[gpui::test]` has its own foreground, so one global id is wrong in all tests but one; the platform crate does not know when GPUI starts, so it would need an init call from the app; and an id comparison cannot stand in for the AppKit check, since AppKit APIs need a `MainThreadMarker`.

## Suggested fix

1. **Bridge.** `MainThread::channel` (used by `start`, which runs inside GPUI's run closure on the foreground, and by `recording`) records `std::thread::current().id()` in the instance; `is_current` and the guard in `ask` compare against it. The field `on_main_thread: fn() -> bool` and its default `torchsnap_platform::is_main_thread` go. Keep a test override in place of `claiming_the_main_thread`. Check every test built on `recording()`: the thread that creates it now counts as the foreground, which is right for a `#[gpui::test]` body but changes tests that relied on "a test thread never is" (doc comment of `claiming_the_main_thread`).
2. **Platform crate.** `is_main_thread()` (`crates/torchsnap-platform/src/lib.rs`, around 126) becomes macOS-only (moved into `src/macos/`, `pub(crate)` if no other crate needs it after step 1), and the stub that returns `false` off macOS goes with its TODO. Its callers are all macOS code today: `macos/bundle.rs`, `macos/app_discovery.rs`, `macos/opener.rs` (checked 2026-11-17 with `rg is_main_thread`).

On macOS both checks pick the same thread, so behaviour there does not change.

## Test

- Bridge: a `MainThread` built by `start()` inside a GPUI test reports `is_current()` true on the test's foreground and false on a spawned thread, without the platform function; `ask` from the foreground returns `OnMainThread` at once (under 100 ms). Red today only off macOS, so on macOS pin it as a characterisation test and show the off-macOS failure by pointing the old field at a function returning `false`.
- Two `#[gpui::test]`s running in parallel each see their own foreground as current (the reason against a global id).
- Platform: the crate builds for a non-macOS target without `is_main_thread` (`just check-portable`).

## Relations

- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md), which does not mention this trap
