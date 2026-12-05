# 102. Run gadget and untrusted-input port calls of windows on core's blocking pool

Date: 2026-11-17

## Status

Accepted

Amended by [106. Run every opener call of windows on core's blocking pool](0106-run-every-opener-call-of-windows-on-core-s-blocking-pool.md)

Amends [90. Cross threads through a main-thread queue and reach core through one port per model](0090-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

ADR 90 says models reach core through `call` and `call_blocking`, and
that a gadget's global shortcut runs on core's blocking pool. Windows may
not use `crate::bridge`, so three window paths called blocking ports on
GPUI's background executor instead: the launcher's `execute` (gadget
code), the launcher's icon read and decode (bytes a gadget supplied) and
the welcome's login item calls. GPUI's macOS dispatcher runs background
tasks without catching a panic, so a panic in one of them aborts the app.
On core's pool the same panic ends as `BridgeError::TaskFailed`.
`GadgetHost::execute` also expects a thread with a current Tokio runtime,
which a GPUI background thread has not.

## Decision

- A port call that a window starts and that can run gadget code, or read
  or decode bytes a gadget supplied, runs on core's blocking pool through
  a model or a struct in `models/` that holds a `BlockingPool`. The
  launcher uses `LauncherJobs`; the welcome uses `LoginItemModel`.
- A panic or a lost job is `BridgeError::TaskFailed`. For an action the
  launcher's footer shows "<title> failed: a background task failed"; for
  an icon the row shows the fallback icon; for the login item the switch
  goes back to its earlier state and the model keeps the error.
- Files under `src/windows/` do not start GPUI background tasks
  (`background_spawn`, `background_executor().spawn`) except the ones
  `tests/architecture.rs` lists with their reason: the three `Opener`
  calls, the awaits of model futures, and the emblem rasteriser.
- The launcher view owns the task of an icon load, which starts its job
  when first polled, so a launcher that closes before that starts no
  decode. An action runs in a task the launcher does not own, and its
  result is applied in two parts. A `Dismiss` is applied only while the
  launcher that ran the action is still the open one. The footer text is
  dropped with the launcher view.

## Consequences

- `GadgetHost::execute` runs on a thread with a Tokio runtime, as its
  documentation requires.
- A job that already started runs to its end after its caller is gone,
  and its result is discarded.
- A `Dismiss` that arrives after its launcher closed no longer closes the
  launcher shown next or clears the query a hide kept.
