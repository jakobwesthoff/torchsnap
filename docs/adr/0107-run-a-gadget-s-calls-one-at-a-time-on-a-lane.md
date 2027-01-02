# 107. Run a gadget's calls one at a time on a lane

Date: 2026-11-20

## Status

Accepted

## Context

Torchsnap calls into a gadget for many reasons. The user runs one of its
actions, a timer fires, a setting changes, or a network request that the
gadget started is done. These calls come from several threads.

A gadget can work on only one call at a time. So an action of the user may
have to wait behind a call that nobody is waiting for, and a single call can
take up to two minutes before the host, the part of Torchsnap that runs the
gadgets, stops it (ADR 111).

## Decision

**Each gadget has one lane, a queue that the host works off one call at a
time.** The reasons for a call wait there as events, and the host hands them
to the gadget's function `update`. Open views of the gadget use the same
lane (ADR 6). They take turns with the other events, so a busy view cannot
hold those up.

**What the user did gets a call of its own.** This holds for an action, an
action of a settings page and a global shortcut. What the gadget may ask for
in its answer, such as closing the launcher, depends on the event (ADR 208).
If events shared a call, the host could not tell which of them the answer
belongs to.

**Other events share a call.** Timer ticks, setting changes, finished
requests and clipboard changes that wait together reach the gadget in one
call, oldest first. A new tick replaces a waiting tick of the same timer,
and a new value replaces a waiting change of the same setting. Both stay
when a finished request waits between the two, as what the gadget does with
its result may depend on the earlier value. They also stay when a call of
its own, such as an action, waits between them, as the gadget gets its
events in order.

**A caller does not wait for as long as the call may run.** Whoever needs
the answer, such as the launcher after an action, waits at most 3 seconds
for the call to start. A call that has not started by then is removed and
never runs. Once it has started, the caller waits 12 seconds more: the 10
seconds after which the host reports such a call as slow (ADR 111), and a
margin of 2. Then the user reads "The gadget is still working on it". The
call itself goes on. Its late answer counts like the answer to an event that
nobody waits for.

**A search does not use the lane, and a busy gadget is left out of it.** The
host asks the gadget directly, but the search still has to wait until no
other call runs. Each waiting search keeps a thread, and every key press
starts a new one. So the host leaves the gadget out once a call has run for
more than 500 ms, and also while the gadget starts. It waits for a shorter
call, so that the gadget still answers the query typed last. When the gadget
is free again, the host asks it for the query on screen (ADR 180).

**The lane opens when the start is done.** A starting gadget runs its own
start code, describes its search prefixes and views, and last answers one
`update` without events. Whatever arrives before that waits in the lane, so
nothing reaches a gadget that is only half started.

## Consequences

- A long `update` holds up everything else on the lane. An action behind it
  is given up after 3 seconds, and searches leave the gadget out. Work that
  takes long belongs in a task (ADR 108).
- "The gadget is still working on it" does not mean that the action failed.
  It can still take effect, and the log then has a warning that says what
  the host did with the late answer.
