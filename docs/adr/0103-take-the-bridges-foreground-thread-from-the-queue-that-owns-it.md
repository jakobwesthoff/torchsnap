# 103. Take the bridge's foreground thread from the queue that owns it

Date: 2026-11-17

## Status

Accepted

Amends [90. Cross threads through a main-thread queue and reach core through one port per model](0090-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

`MainThread::ask` refuses to run on the GPUI foreground, since the
foreground would wait for the closure it has queued for itself. ADR 0090
leaves open what decides that the caller is the foreground. The check
was `torchsnap_platform::is_main_thread`, which answers false on every
thread outside macOS, so an `ask` on the foreground there blocks it for
the full 2 s timeout and fails with `Timeout`. In tests the platform
check never matches, so a test replaced it with a stub.

GPUI's foreground is not the process's main thread in tests: each
`#[gpui::test]` has a foreground of its own on the test's thread, and
`cargo test` runs tests on several threads.

## Decision

Two questions get two separate checks.

- Whether the caller is the GPUI foreground belongs to the bridge.
  `MainThread` records the id of the thread that created it (`start`
  runs inside GPUI's `run` closure, `recording()` on a test's thread),
  and `is_current` and the guard in `ask` compare against that id. No
  process-wide thread id exists, and no function answers the question
  for the whole process.
- Whether the caller is AppKit's main thread stays in the platform
  crate as a macOS-only function. The macOS services use it in debug
  assertions that blocking calls stay off that thread. No other crate
  calls it, and no stub exists for other platforms.

On macOS both checks name the same thread in the app.
