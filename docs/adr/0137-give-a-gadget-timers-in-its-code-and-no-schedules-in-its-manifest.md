# 137. Give a gadget timers in its code and no schedules in its manifest

Date: 2026-12-03

## Status

Accepted

## Context

Some gadgets have work that comes back regularly. The calculator, for
example, deletes old entries of its history every 30 minutes.

There are two usual ways to ask for such work. A gadget can start a timer in
its code, which calls it once every interval. Or its manifest, the file that
describes the gadget to Torchsnap, can have a schedule in the form of cron,
which names points in time such as "every day at 3 a.m.".

A schedule promises more than Torchsnap can keep. A gadget runs only while
Torchsnap runs and the gadget is turned on, and a missed point in time is
not made up for. So no gadget could rely on one. Schedules would also need
their own parser, their own kind of event and a second mechanism beside the
timers.

## Decision

**A gadget does regular work with a timer in its code.** It returns the
timer from `subscriptions`, the function that lists what the gadget wants to
hear about:

```rust
Sub::every("retention", Duration::from_secs(30 * 60), Msg::CleanUp)
```

Each tick reaches the gadget's `update` as the message named there. The
timer needs no open view and no open launcher. It runs for as long as the
gadget is turned on and lists it. When exactly the ticks come is decided in
ADR 138.

**The manifest has no schedules.** A manifest with a `[schedules]` table is
refused, with a text that points to `Sub::every`. Other unknown tables only
lead to a warning (ADR 18). With a schedule that would not do, as the gadget
would load and its work would never run.

## Consequences

- A gadget that wants to act at a time of day computes how long it is until
  then. It asks for a timer with that interval and `.exactly()` (ADR 138),
  or sleeps in a task (ADR 108), and computes anew after each tick.
- A manifest written for another version of the gadget API is not refused
  for its schedules. Torchsnap reads only its head and says that the version
  does not fit (ADR 64).
