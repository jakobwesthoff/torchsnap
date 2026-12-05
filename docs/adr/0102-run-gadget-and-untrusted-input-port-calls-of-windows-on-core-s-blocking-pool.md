# 102. Run gadget port calls of windows on core's blocking pool and untrusted image decodes on a pool of their own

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

Decoding a picture that a gadget or a website supplied runs code that can
take very long on a hostile input, and a thread cannot be interrupted. On
core's pool a decode that never ends holds a thread that gadget calls need.

## Decision

- A port call that a window starts and that can run gadget code runs on
  core's blocking pool through a model or a struct in `models/` that holds
  a `BlockingPool`. The launcher uses `LauncherJobs`; the welcome uses
  `LoginItemModel`.
- The read and decode of an image that a gadget or a website supplied runs
  on the image pool, `ImagePool::shared()` in `torchsnap-core`: a runtime
  of its own with two threads of 8 MiB stack. It holds at most 64 jobs,
  running and queued, and refuses more at once. The launcher's icons
  (`LauncherJobs::icon`), the gadget icons of Settings
  (`GadgetsModel::icon_image`) and the decode of a website's favicon in the
  website metadata service use it. Pictures the app ships are decoded
  elsewhere.
- A panic or a lost job is `BridgeError::TaskFailed`; a job the image pool
  refuses is `BridgeError::PoolFull`. For an action the launcher's footer
  shows "<title> failed: a background task failed"; for an icon the row
  shows the fallback icon; for the login item the switch goes back to its
  earlier state and the model keeps the error.
- An icon job answers within 15 seconds of its submission, queue time
  included, or the row shows the fallback icon. A launcher row keeps that
  fallback icon until the icon cache evicts it. A gadget icon of the
  settings page is asked for again after 60 seconds when the pool did not
  answer, and is not asked for again when the picture could not be decoded.
- A favicon decode that takes longer than 10 seconds, or that the pool
  refuses, leaves the favicon out of the lookup result. The result is not
  written to the cache; the service keeps it in memory for 60 seconds and
  serves it without a network request, and the store decodes nothing in that
  time.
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
  and its result is discarded. A job that no thread has taken is
  cancelled and never runs, but keeps what it captured until a thread takes
  and drops it.
- A decode that never ends keeps its image pool thread until the app
  restarts. While two such decodes run, every later icon, installed-app
  icons included, falls back after 15 seconds, and gadget calls on core's
  pool are not affected. The pool's count of 64 includes running jobs and
  cancelled jobs that no thread has taken, so enough fallbacks behind two
  hung decodes fill it and it refuses every job until the app restarts.
- A `Dismiss` that arrives after its launcher closed no longer closes the
  launcher shown next or clears the query a hide kept.
