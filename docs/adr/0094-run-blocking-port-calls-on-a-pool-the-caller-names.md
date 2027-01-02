# 94. Run blocking port calls on a pool the caller names

Date: 2026-11-17

## Status

Accepted

## Context

A window reaches the rest of Torchsnap through ports, traits whose calls run
a gadget's code, read a file or ask the operating system (ADR 93). Many of
these calls take their time. On the thread that draws the windows, each of
them would freeze the app until it returns.

GPUI, the UI framework, has background threads of its own for such work. But
on macOS it does not catch a panic there, so a panic in such a call ends the
whole app. Code that runs a gadget also expects a thread that belongs to
tokio, the library for asynchronous work that the host logic runs on, and
GPUI's threads don't.

## Decision

**A port call that takes its time blocks, and the code that makes the call
runs it on a pool.** A pool is a set of threads for blocking work. The call
itself does not move to another thread, so the caller decides where it runs.

In the app this is the pool of the host logic's tokio runtime. There a panic
ends only the job, and the caller gets an error. The press of a global
shortcut runs on this pool too, as it may call a gadget. Models and services
hold the pool as a `BlockingPool`, and usually take the one that
`AppPool::of` hands out. A test hands in another one, which runs, holds back
or loses a job as the test wants. Decoding a picture that a gadget or a
website supplied has a pool of its own, as such a decode may never end
(ADR 95).

**A window does not start the work itself.** It asks a model, or a service
such as `LauncherJobs` for the actions of the launcher and `OpenerJobs` for
opening links and files. These hold the pool. Files under `src/windows/`
start no background task of GPUI, which the architecture test checks.

**Whoever keeps the task decides whether the work still happens.** A job waits
until a thread is free. When the task that waits for the job is dropped
before that, the job never runs. So there are two cases:

- A page that loads something keeps the task in a field. When the page goes
  away, nobody needs the answer and the load goes with it.
- Something the user asked for, such as clearing a cache, is awaited in a
  detached task. So it also happens when the window closes first.

One call is an exception. `ShortcutsPort::trigger` starts its work itself
and returns, as nobody waits for it.

## Consequences

- Whoever adds a port call that blocks has to see that each caller uses a
  pool.
- A job that has started runs to its end, as a thread can't be interrupted.
  When nobody waits for it any more, its result is dropped.
- A job that panicked or got lost comes back as an error
  (`BridgeError::TaskFailed`). The caller shows it like any other failure.
- A window that needs a background task of GPUI after all is entered in
  `BACKGROUND_ALLOWLIST` of the architecture test, with the reason.
