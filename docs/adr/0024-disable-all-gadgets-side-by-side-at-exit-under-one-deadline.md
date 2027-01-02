# 24. Disable all gadgets side by side at exit under one deadline

Date: 2026-04-05

## Status

Accepted

## Context

When Torchsnap quits, each gadget that runs gets a last call, `disable()`.
There it can save what it still holds and end its work. Torchsnap has to
wait for these calls, as the process takes the gadgets with it when it ends.

A gadget can be slow to stop. Waiting for one gadget after the other would
add these times up. A gadget can also be busy with a call that hangs, and
such a call ends by itself only after up to two minutes (ADR 111).

GPUI, the UI framework, gives asynchronous work at quit 200 ms and then
cuts it. That is too little for a gadget that saves something.

## Decision

**At exit the host disables all running gadgets at the same time, each on a
thread of its own, and waits for every one of them.** So the exit lasts as
long as the slowest gadget and not as long as all of them together.

**First, nothing new may start.** From the beginning of the exit the host
drops every change to a gadget, such as a press of its switch, and tells
every gadget to take no more work. Only then does it wait for the first
one. A start that is still running is cut (ADR 200), and the host waits
until it has ended. Otherwise Torchsnap could end with a gadget that
started and was never disabled.

**All gadgets share one deadline of 10 seconds.** It is for the calls that
still run when the exit begins. A call that has not ended by then is cut,
and one that had already run for more than 2 seconds is cut at once
(ADR 109). Because the deadline is the same for all gadgets, the short
waits for the cut calls overlap too. The time is the same that a gadget
gets when the user turns it off: one promise, `TEARDOWN_LIMIT`, for every
way in which a gadget is stopped.

**The exit blocks the main thread,** because of the 200 ms above. So that
the user does not look at a frozen app, Torchsnap first closes every window
and makes the tray icon do nothing. The icon itself stays until the process
ends.

## Consequences

- Every running gadget can delay the exit. When no call is running, it
  lasts as long as the slowest gadget takes to stop.
- The exit can take longer than 10 seconds. Closing an open view and
  `disable()` have 10 seconds each, and they start only after the gadget's
  running call has ended.
- A gadget whose call was cut gets no `disable()`. The cut stops the
  gadget's instance, its running copy, for good, so no further call can run
  in it. What the gadget must not lose, it has to save while it runs.
