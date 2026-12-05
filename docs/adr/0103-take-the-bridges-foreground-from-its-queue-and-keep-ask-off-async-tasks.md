# 103. Take the bridge's foreground from its queue and keep ask off async tasks

Date: 2026-11-17

## Status

Accepted

Amends [90. Cross threads through a main-thread queue and reach core through one port per model](0090-cross-threads-through-a-main-thread-queue-and-reach-core-through-one-port-per-model.md)

## Context

`MainThread::ask` refuses to run on the GPUI foreground, since the
foreground would wait for the closure it has queued for itself. ADR 0090
leaves open what decides that the caller is the foreground, and where
`ask` may be called from.

The check was `torchsnap_platform::is_main_thread`, which answers false
on every thread outside macOS, so an `ask` on the foreground there blocks
it for the full 2 s timeout and fails with `Timeout`. In tests the
platform check never matches, so a test replaced it with a stub. GPUI's
foreground is not the process's main thread in tests: each
`#[gpui::test]` has a foreground of its own on the test's thread, and
`cargo test` runs tests on several threads.

Core's shortcut reactor called `HostServices::register_shortcuts` inside
an async task. The GPUI adapter answers that call with `ask`, so a tokio
worker waited up to 2 s while the foreground was busy. On a timeout the
adapter reported every shortcut as refused, although the registrations of
the previous round still worked.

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

`ask` is called from the blocking pool or from a plain thread. It is not
called from an async task or from the foreground. No debug assertion
enforces this: `tokio::task::try_id()` returns an id inside
`spawn_blocking` as it does inside an async task (measured on tokio
1.54.1), and tokio has no other public way to tell the two apart.

Core's shortcut reactor runs each registration on the blocking pool and
awaits it, so registrations stay serial and signals that arrive meanwhile
coalesce into one more.

`HostServices::register_shortcuts` returns `Result`. `Err` means the host
could not carry the request out. The outcome is unknown, because a
closure that had started when the `ask` timeout fired still runs to its
end. Core then treats each key by what it knows:

- A key whose shortcut equals the one of the last answered registration
  keeps the state it had.
- A key that is new or changed shows the failure as its rejection.
- The round's own planning problems (missing, invalid, taken) stay.

After such a round the reactor runs one more registration without a
signal. That retry is not retried; the next signal starts over. A round
during quit fails at once, so its retry fails at once too. When the retry
fails as well, the state shown can differ from what the OS holds until
the next change of a shortcut setting.

On macOS both foreground checks name the same thread in the app.

## Consequences

- An `ask` on the foreground fails at once with `OnMainThread` on every
  platform. Off macOS it no longer blocks the foreground for the 2 s
  timeout.
- Tests need no stub for the foreground check. A `recording()` queue
  counts the thread that created it as its foreground, so tests that run
  in parallel each have their own.
- A shortcut registration no longer holds a tokio worker while it waits
  for the foreground.
- When the host does not answer a registration in time, a shortcut that
  did not change keeps its state in Settings instead of showing as
  refused, and one more registration follows.
- Nothing checks at run time that `ask` stays off async tasks. A call
  from one blocks a tokio worker for up to 2 s.
- After a failed retry, Settings can show a state that differs from what
  the OS holds until the next change of a shortcut setting.
