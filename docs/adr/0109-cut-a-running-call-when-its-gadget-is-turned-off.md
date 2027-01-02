# 109. Cut a running call when its gadget is turned off

Date: 2026-11-20

## Status

Accepted

## Context

The user can turn a gadget off at any moment, also while the gadget is
working on a call. The gadget may be about to finish and only need a moment
to save something. It may also hang in a loop that never ends.

A call into a gadget may run for up to two minutes before the host, the part
of Torchsnap that runs the gadgets, stops it (ADR 111). If a turn-off waited
for that, a hanging gadget would stay on for the whole time.

## Decision

**A turn-off waits up to 10 seconds for a running call and then cuts it.**
In these 10 seconds the gadget can save, clean up and finish. They are the
same for every way a gadget ends, so a gadget has as much time when
Torchsnap quits (ADR 24). The constant is `TEARDOWN_LIMIT` in
`crates/torchsnap-gadget-runtime/src/runtime/limits.rs`.

Nothing new begins meanwhile. The host first closes the gadget's lane, the
queue of its calls (ADR 107). The calls that wait there are dropped, the
timers stop, and the requests the gadget has started are cancelled.

**A call that has already run for more than 2 seconds is cut at once.** It
will hardly end in the few seconds that the host would wait for it.

**The cut reaches the call also where it waits.** It stops a loop in the
gadget's code, a sleep, a SQL statement and the wait for the program that
opens a link. The host gives the call 1 second to end. If the call still
hangs after that, the host releases what it holds for the gadget on a
separate thread and waits for that 1 second more. Then the turn-off is over.

**A cut is not a crash.** The user wanted the gadget to stop, so the host
does not start it again (ADR 186). It writes a warning to the log.

**A gadget that was not cut gets to clean up.** The host closes its open
views and calls its `disable`. Each of these calls may take 10 seconds.

A turn-off cuts only a gadget that has started. One that arrives during a
start waits until the start has ended (ADR 200).

## Consequences

- Turning off a gadget that hangs takes up to about 12 seconds.
- The cut stops the gadget for good. Its `disable` no longer runs, so what
  it would have saved there is lost.
- A call that the cut can't reach, for example in a long SQL instruction
  (ADR 114), runs on in the background after the gadget is off.
- Whoever adds a call to the host that can wait has to make it end on the
  cut as well.
