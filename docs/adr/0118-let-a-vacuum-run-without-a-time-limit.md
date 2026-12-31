# 118. Let a vacuum run without a time limit

Date: 2026-12-30

## Status

Accepted

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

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

A call has one clock, which the epoch callback, the waits of the host imports
and the watch for slow calls read. The `VACUUM` holds that clock while it
runs. Its statement ends when the gadget is turned off, and otherwise has a
deadline one day away.

**A call that a turn-off or a quit waits for keeps its limit,** such as
`disable`. A `VACUUM` there runs under the call's time limit, as ADR 44
promises a turn-off and a quit no longer wait than that.

## Consequences

- Turning the gadget off, quitting and ending the call work as for any
  statement. SQLite stops while it copies the rows. Nothing stops the copy back
  into the file: the call ends anyway, the worker finishes behind it, and the
  database is intact either way. A gadget turned off during that copy cannot
  start again until it has ended.
- The gadget answers nothing while its `VACUUM` runs, since an instance runs
  one call at a time. Searches skip it, as they do behind any long call.
  Those of its first 500 ms wait for it.
- A gadget that vacuums in a loop can stay in one call for as long as it
  likes. The time between two vacuums counts, and the user can turn the gadget
  off, except in the case below.
- A gadget that vacuums in its start while the user turns it on in Settings
  holds up that switch and every other settings change until the `VACUUM` ends.
