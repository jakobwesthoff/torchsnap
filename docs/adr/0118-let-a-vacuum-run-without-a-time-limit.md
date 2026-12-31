# 118. Let a vacuum run without a time limit

Date: 2026-12-30

## Status

Accepted

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Amended by [130. Lock a gadget's switch while the gadget starts](0130-lock-a-gadget-s-switch-while-the-gadget-starts.md): turning the gadget off no longer ends a `VACUUM` in its start, only a quit does, and other settings don't wait for it.

## Context

A gadget shrinks its database with `db.vacuum()`, for which the host runs
SQLite's `VACUUM` (ADR 45). ADR 45 runs it under the call's time limit like a
statement. The time of a `VACUUM` grows with the database, and one that the
limit stops leaves the database as large as before, so the next try has the
same work to do.

## Decision

**The time of a gadget's `VACUUM` does not count.** It counts neither against
the call's time limit nor towards the report of a slow call, and the call goes
on with the time it had left.

A call has one clock, and everything that limits or reports its time reads it.
The `VACUUM` stops that clock while it runs. Turning the gadget off ends the
`VACUUM`. Otherwise it has a deadline of one day, which only a hung disk
reaches.

**A call that a turn-off or a quit waits for keeps its limit,** such as
`disable`. A `VACUUM` there runs under the call's time limit, because ADR 44
bounds how long a turn-off and a quit wait.

## Consequences

- A `VACUUM` has two steps: SQLite copies the rows into a new database, then
  copies that back into the file. Turning the gadget off or quitting stops the
  first step. Nothing stops the second: the call ends anyway, and the copy
  finishes in the background. The database is intact either way, but the gadget
  can't start again until the copy has ended.
- The gadget answers nothing while its `VACUUM` runs, since an instance runs
  one call at a time. A search waits for it during the first 500 ms of the call
  and skips the gadget after that, as with any long call.
- A gadget that vacuums in a loop can stay in one call for as long as it likes.
  Only the time between two vacuums counts. The user can still turn the gadget
  off.
- In one case the user can't. A gadget that vacuums in its start while the user
  turns it on in Settings holds up that switch and every other settings change
  until the `VACUUM` ends.
