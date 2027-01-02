# 108. Run a gadget's async work in tasks over host requests

Date: 2026-11-20

## Status

Accepted

## Context

A gadget often has to wait for something outside, such as an answer from the
network or a command that runs for a while. The host, the part of Torchsnap
that runs the gadgets, calls into a gadget one call at a time (ADR 107). If
the gadget waited inside such a call, every other event would wait with it,
and a view of the gadget would stop reacting to keys.

Calls that are async themselves would be one way out. The host would then
have to keep a table of unfinished calls, give each a deadline and match
late answers to them. It would also change everything that makes a call.
While the `update` of a view waited, the view would either block its other
events or get them in the middle of its own update. Wasmtime, the library
that runs the gadgets, called its support for async calls "very incomplete"
in version 49.0.5.

A gadget stays in memory as long as it is turned on. So something that waits
can stay there between two calls.

## Decision

**No call into a gadget is async. Whatever waits runs in a task.** A task is
a piece of async code in the gadget. Each call answers at once. The calls
for an event, a search or the start of the gadget may start tasks. The
gadget SDK has two forms: `Cmd::task` ends in a message for the gadget's
`update`, for work that changes its state, and `Cmd::run` ends without one,
for example after it has stored rows. An action whose work takes long
answers at once, for example by closing the launcher, and a task does the
rest.

**A task waits on requests, which the host works off outside the call.**
When the task fetches a page, the gadget asks the host to start that request
and gets a number back. The host does the work and then sends the event
`completed` with the number. The gadget fetches the outcome with a second
call, and the task goes on. The event does not carry the outcome itself. The
two belong to different packages of the gadget API, and neither package uses
types of the other (ADR 63).

**The gadget API has no blocking call for such work.** A network request, a
command or a question to the user can only be started as a request.
Settings, SQL, files, assets and writes to the clipboard stay plain calls
that answer directly. They hold up only the gadget's own lane and never the
window. One of them gets a second form for tasks when a gadget shows that
the plain call takes too long.

**The host checks a request when it starts.** A request that the manifest
does not permit is refused at once with the reason. So is one too many, as
the number of requests a gadget may have at a time is bounded. The values
are in `crates/torchsnap-gadget-runtime/src/runtime/requests.rs`.

**A task belongs to whoever started it, the gadget or one of its open
views.** When the view closes, the host cancels the requests of its tasks,
also if the gadget's own clean-up never runs. Work that has to outlive the
view belongs to the gadget, which the view asks for it with `to_gadget`.
When the gadget is turned off, all its requests end, and it can't start new
ones. A new task with the key of a running one replaces it, which cancels
what the old one waited for.

**Tasks run only inside calls.** The SDK continues the tasks of an owner
only while the host calls the gadget for that owner. Tasks that keep
starting others could hold such a call forever. So the SDK goes through the
ready tasks at most 64 times in a call and then asks the host for another
one, which comes 50 ms later at the earliest. Waiting events get their turn
in between.

## Consequences

- A task that computes for long without waiting holds up the lane like any
  other code of the gadget. It has to split its work and sleep in between,
  which is what the SDK's jobs do (ADR 143).
- An error of a task has no caller that waits for it. `Cmd::run` writes it
  to the log, and `Cmd::task` has to hand it to `update` in its message.
- A task that panics crashes the gadget, as any panic in it does (ADR 186).
- Cancelling a command kills it with the processes it started. Not
  everything can be stopped: a lookup of a website's title and icon that has
  begun runs to its end, and only its outcome is thrown away.
