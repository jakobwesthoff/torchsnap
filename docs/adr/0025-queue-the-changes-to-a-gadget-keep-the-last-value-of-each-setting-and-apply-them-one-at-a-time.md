# 25. Queue the changes to a gadget, keep the last value of each setting and apply them one at a time

Date: 2026-04-05

## Status

Accepted

## Context

The user changes a gadget's settings in Torchsnap's Settings, and the host,
the part of Torchsnap that runs the gadgets, tells the gadget about each
change. A slider that the user drags changes its setting many times a
second. If the gadget is slow to handle a change, the next ones pile up
behind it or overtake each other. Yet the gadget only needs the last value.

The host also starts and stops gadgets, for example when the user presses a
gadget's switch or clicks **Retry** after a failed start (ADR 23). These
changes and the settings changes come from different threads, and they must
not overlap within one gadget.

## Decision

**Each gadget has a queue for its changes, and a newer change to a setting
replaces the one that still waits.** The new value goes to the end of the
queue. Changes to different settings keep their order. So a gadget that is
slow or still starting gets the last value and not every step in between.
Settings help with this before the queue: they save a change only after
150 ms without another one (ADR 92).

**One thread at a time empties the queue.** Whoever adds a change then tries
to empty the queue. If another thread is already at it, the newcomer leaves
its change to that thread and returns. The emptying thread takes out all
waiting changes at once. What it has taken is no longer in the queue, so a
newer change can't replace it there, and the gadget can still hear the older
value first.

This has a trap, the lost wakeup. The emptying thread finds the queue empty
and is about to stop. Right then another thread adds a change, sees that
somebody is still at work, and leaves. Nobody would apply the change until
the next one comes. So the queue and the mark that somebody empties it are
under one lock, and the thread finds the queue empty and takes the mark away
in the same step. No change can get in between.

**One function applies all kinds of changes.** The thread that empties the
queue also applies what others have added. If each caller brought a function
for its own kind of change, a settings change could be handled as a switch,
or a **Retry** as a settings change. The queue therefore stores with each
change what kind it is, and every caller uses the same function,
`GadgetSlot::apply_queued`.

**The thread that hears of settings changes only fills the queues.** One
thread receives the changes of all settings. A gadget can take minutes to
start, and everything else would wait. So that thread leaves the work to the
blocking pool, the threads for work that may take its time. Only a **Retry**
empties the queue on its own thread, as it waits for the result.

## Consequences

- A slow start or stop of one gadget holds up no other setting and no other
  gadget.
- A caller can return before its change is applied, when another thread is
  emptying the queue. This holds for a **Retry** too.
- A new kind of change to a gadget goes through this queue as a `SlotChange`
  and is handled in `apply_queued`. Only the exit of Torchsnap goes past it
  (ADR 24).
