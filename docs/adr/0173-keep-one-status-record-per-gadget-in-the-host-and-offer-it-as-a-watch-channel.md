# 173. Keep one status record per gadget in the host and offer it as a watch channel

Date: 2026-12-27

## Status

Accepted

## Context

Settings and the launcher tell the user when something is wrong with a
gadget. It may have failed to start or crashed. A running gadget may have
reported a problem, such as a token that stopped working. The host, the part
of Torchsnap that runs the gadgets, may also have something to say about a
gadget, such as a call that runs long.

The host learns of these things in different places. With a store and an
event for each of them, the app has to listen to every event and then read
every store again. It also has to notice when it missed an event, and start
over.

## Decision

**The host keeps one record per gadget, `GadgetStatus`, and all records
together are the value of one watch channel.** A watch channel (from Tokio,
the async runtime) holds the current value and wakes its receivers when that
value changes. `GadgetHost::status` hands out a receiver, and the app turns
it into a stream for its models.

A record says that the gadget is starting or why it does not run, what
problem it reported and what the host notes about it. A gadget with nothing to say has no record. A
change that leaves every record as it was wakes nobody.

There is one exception to that rule. The host also wakes the receivers when
a gadget starts or stops, even if no record changed. A search prefix that
two gadgets claim goes to one of those that run (ADR 121), so Settings have
to read again who owns it.

**A reported problem belongs to the run that reported it.** The gadget sets
it with the effect `report-problem`, and Settings show it under the gadget's
switch. It goes when the gadget takes it back with `clear-problem`, is
turned off, crashes or starts again. `clear-problem` removes only this
problem. A failed start or a crash stays in the record.

**Problems with shortcuts have a watch channel of their own,**
`GadgetHost::shortcut_problem_changes`. An example is a key combination that
another program has taken.

## Consequences

- A receiver gets all records with each change. It can skip a value when
  changes come quickly, but it always ends up with the newest one, so it
  never has to catch up.
- What happens to a record at a step, such as a start or a crash, is written
  in one method of `GadgetStatusStore`. A new kind of status goes through
  these methods, so that each step clears what no longer holds.
- The record is there to be shown. The host decides nothing by it.
