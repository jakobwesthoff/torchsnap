# 130. Lock a gadget's switch while the gadget starts

Date: 2026-12-31

## Status

Accepted

Amends [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md)

Amends [13. Coalesce a gadget's settings changes and drain them through one handler without a lost wakeup](0013-coalesce-a-gadget-s-settings-changes-and-drain-them-through-one-handler-without-a-lost-wakeup.md)

Amends [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amends [118. Let a vacuum run without a time limit](0118-let-a-vacuum-run-without-a-time-limit.md)

## Context

A gadget starts when Torchsnap launches, when the user turns it on in
Settings, after a crash and on **Retry**. The start runs the gadget's own code
and the migrations of its database, so it can take minutes.

A switch turned on in Settings started the gadget on the one thread that
applies settings changes. While the start ran, the thread applied nothing
else. That included the switch-off that was meant to cut the start short, as
it came from the same thread. Settings did not show that a start was running.

## Decision

**The switch is locked while its gadget starts.** This holds for every start.
From the first moment a press does nothing, and the switch looks as before.
After one second it takes the disabled look, and Settings show "Starting
`<name>`..." under the gadget's row and on its page. The wait keeps a quick
start from making the switch flicker.

The text explains the lock, so it also shows for a gadget without a switch and
for one whose switch is off. A **Retry** keeps its own text, "Retrying
`<name>`...".

**The gadget's status says that it starts.** Settings read the lock and the
text from the status record, as they read a failed start or a crash. The host
itself decides nothing by it.

**Only a quit cuts a start.** A switch-off waits in the gadget's queue until
the start has ended, and the gadget stops then.

**The settings thread only queues a gadget's change,** and the blocking pool
applies it. A **Retry** still applies the queue on its own thread, as it waits
for the result.

## Consequences

- A start that hangs keeps the switch locked until it reaches its limit: 2
  minutes for a call into the gadget, 5 minutes for a migration and a day for
  a `db.vacuum()`. Before that only quitting Torchsnap ends it.
- A gadget's slow start or stop holds up no other setting, and the settings
  thread no longer falls behind because of one.

Rare cases are left as they are:

- The settings model writes a change 150 ms after the last change, so a switch-off pressed
  just before the lock can arrive during the start. The switch then shows off,
  locked, and the gadget stops once it has started.
- Turning a gadget off can take about 12 seconds when a call hangs (ADR 44).
  Turned on again meanwhile, it starts after the stop, and the switch shows on
  without a text until then.
- When two gadgets that claim the same prefix are turned on within one start,
  the one whose start ends first owns the prefix.
- A switch that had the keyboard focus loses it to the window after the
  second, as every disabled control does.
