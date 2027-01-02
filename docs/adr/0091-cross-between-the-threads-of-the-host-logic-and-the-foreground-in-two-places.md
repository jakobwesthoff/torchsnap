# 91. Cross between the threads of the host logic and the foreground in two places

Date: 2026-11-17

## Status

Accepted

## Context

Torchsnap's code runs in two worlds. The windows and their state live on one
thread, which GPUI, the UI framework, calls the foreground. No other thread
may touch them. The rest, such as the gadgets and the updates, we call the
host logic. It runs on the threads of tokio, a library for asynchronous
work.

The two need each other. A window shows which gadgets there are, and has to
follow when one of them changes. The host logic asks the app to show a
window or to register a keyboard shortcut, and often has to wait for the
answer.

Waiting is the dangerous part. While the foreground waits, every window is
frozen. And when code on the foreground waits for the foreground, it waits
for itself and never goes on.

## Decision

**There is one crossing for each side that starts one, and both are in
`src/bridge/` of the app.**

**When the host logic needs the foreground, `MainThread` carries a closure
there.** `post` hands a closure over and does not wait. `ask` waits for the
answer, for at most 2 seconds. When the time is over and the closure has not
started, it does not run any more. One that has started runs to its end, so
the caller can't know whether it took effect.

Once Torchsnap quits, `ask` fails at once and `post` drops its closure. The
foreground is busy then, as it waits for the gadgets to stop. A gadget that
asks the app for something while it stops would only wait in vain.

**When a model needs the host logic, it uses a `BlockingPool` or `pump`.** A
model is the state behind a window. Through the pool it runs blocking work
on the threads of the host logic and gets the result back (ADR 94). `pump`
follows a stream, such as the changes of the settings, and hands each item
to the model. The model keeps the task of the stream, so the stream ends
when the model goes away. Some code reads a stream in a task of its own
instead and keeps that task in the same way. The launcher does so for a
search that it started, and the developer console because it also has to
notice the end of its stream.

**The bridge itself knows which thread is the foreground.** `MainThread`
remembers the thread that created it, and an `ask` from there fails at once.
The operating system can't answer this question for every case. On Linux
there is no such check, and in tests each test has a foreground of its own,
on its own thread.

Whether a thread is the main thread of macOS is another question. Only
`torchsnap-platform` asks it, in assertions that a call which blocks does
not run there.

## Consequences

- `ask` blocks its thread, so call it from the host logic's pool for
  blocking work or from a plain thread. From an async task it would hold one
  of tokio's threads for up to 2 seconds. Nothing checks this, as tokio has
  no public way to tell an async task from a job on that pool.
- After an `ask` that timed out, the caller has to cope with not knowing
  what happened. ADR 96 decides this for keyboard shortcuts.
- A source that sends many items in a short time bundles them first, as the
  developer console's does.
- A test creates the queue with `MainThread::recording()` and decides itself
  when the closures run.
