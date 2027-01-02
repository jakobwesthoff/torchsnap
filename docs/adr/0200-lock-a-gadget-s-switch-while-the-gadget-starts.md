# 200. Lock a gadget's switch while the gadget starts

Date: 2026-12-31

## Status

Accepted

## Context

A gadget starts when Torchsnap launches, when the user turns it on in
Settings, after a crash and when the user clicks **Retry**. The start runs
the gadget's own code. It also brings the gadget's database up to date with
the migrations, SQL files that set up its tables. So a start can take
minutes.

The host, the part of Torchsnap that runs the gadgets, applies the changes
to one gadget one after the other. A press that turns the gadget off during
its start therefore has no effect until the start is over. Settings have to
show that, or the user presses a switch that seems to be broken.

## Decision

**The switch of a gadget is locked while the gadget starts.** This holds for
every start. A press on the switch does nothing.

For the first second the switch looks as always, so that it does not flicker
at a quick start. After that it looks disabled, and Settings show "Starting
`<name>`..." under the gadget's row and on its page. The text explains the
lock. It also shows for a gadget that has no switch, and for one whose
switch is off. During a **Retry**, Settings show "Retrying `<name>`..."
instead.

**Settings learn of the start from the gadget's status record** (ADR 173),
as they learn of a failed start or a crash. The lock exists only there. The
host itself decides nothing by it.

**Only quitting Torchsnap cuts a start.** A switch-off that reaches the host
during a start waits in the gadget's queue of changes (ADR 25), and the
gadget stops once it has started.

## Consequences

- A start that hangs keeps the switch locked until it runs into its time
  limit. That is 2 minutes for a call into the gadget, 5 minutes for the
  migrations and a day for a `db.vacuum()`, which rebuilds the database
  file. Before that, only quitting Torchsnap ends the start.
- A switch-off can still arrive during a start, when the user presses the
  switch just before the lock. Settings write a change 150 ms after the last
  one (ADR 92). The switch then shows off and is locked until the start
  has ended, and the gadget stops after that.
