# 138. Spread the gadgets' timers and the host's recurring jobs over the wall clock in one service

Date: 2026-12-03

## Status

Accepted

## Context

Some work in Torchsnap comes back regularly. Gadgets have timers (ADR 137),
for example to delete old entries of a history. The host, the part of
Torchsnap that runs the gadgets, has such work of its own: it removes old
titles and icons of websites from its cache every 30 minutes.

The simple way is that each piece of work waits for its interval from the
moment it starts. Then everything with the same interval runs at the same
moment. Gadgets that start together with Torchsnap would have timers that
tick within milliseconds of each other.

Waiting this way also fails when the computer sleeps. The clock that such a
wait uses stands still while a Mac sleeps. Work that was due in ten minutes
when the Mac fell asleep still waits for ten minutes when it wakes up hours
later.

## Decision

**One service runs the timers of the gadgets and the recurring jobs of the
host, and it places each at fixed times of the wall clock.** The service is
`RecurringWork` in `crates/torchsnap-base/src/recurring.rs`.

One piece of work with an interval of 30 minutes runs, for example, at 10:07
and 10:37, and another one at 10:21 and 10:51. The service computes the
place from the name of the work, through a hash. For a timer, the name is
the id of the gadget and the key of the timer. So different work spreads
out, and the same work has the same times after every restart. Nothing has
to be stored for that, and nothing is random.

The check for updates is not part of this service, as it belongs to the app
and not to the host. It has a timer of its own, which compares the wall
clock every 15 minutes.

**Work that is missed during sleep runs once after waking up.** The service
never waits longer than 60 seconds before it looks at the wall clock again.
So it soon notices that a time has passed, runs the work and goes on with
the next time. It does not make up for each run that was missed.

**Work can ask for a first run soon after the start.** A cleanup then does
not have to wait for its next fixed time. The first run comes 1 to 10
minutes after the start. A second hash of the name picks the moment, so
these runs are spread out too.

**A timer can ask to be exact.** It then ticks one interval after it was
started, and so on, without a fixed place on the wall clock. Time in which
the computer sleeps does not count. This is for a clock that a view shows
and for a short poll in an open view. In the SDK it is `.exactly()`, and the
early first run is `.soon_after_start()`.

**The hash is written out in the crate.** The default hash of Rust may
change between versions, and with it all the times would move.

## Consequences

- A gadget's timer does not tick one interval after the gadget started. An
  author who needs that asks for `.exactly()`.
- The service calls the work on the thread of the timers. A gadget's timer
  only puts a tick into the queue of the gadget's calls (ADR 107). A job of
  the host that blocks, for example because it deletes files, has to be
  registered with `register_host_job`, which runs it on a thread where it
  may block.
- Two runs of a host job can overlap, as the next one does not wait for the
  last. The same job can also run twice within a few minutes after the
  start. So a host job must do no harm when it runs twice, such as one that
  only deletes what is too old.
- Tests move the time by hand with `ManualTime` and never have to wait.
