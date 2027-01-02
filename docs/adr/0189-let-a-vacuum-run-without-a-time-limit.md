# 189. Let a vacuum run without a time limit

Date: 2026-12-30

## Status

Accepted

## Context

When a gadget deletes rows, its database file stays as large as it was.
SQLite keeps the free space for later. To give it back to the system, SQLite
has the command `VACUUM`, which builds the database anew without the free
space. A gadget can't run that command itself (ADR 20), so it asks the
host, the part of Torchsnap that runs the gadgets, with `db.vacuum()`.

A `VACUUM` takes longer the larger the database is. Each call of the host
into a gadget has a time limit (ADR 111). If that limit stopped the `VACUUM`,
the database would be as large as before, and the next try would have the
same work to do.

## Decision

**The time of a `VACUUM` does not count.** It counts neither towards the
time limit of the call nor towards the report of a slow call. After it, the
call goes on with the time it had left.

One clock measures the time of a call, and everything that limits or reports
that time reads it. So the host only has to stop this clock while the
`VACUUM` runs.

The `VACUUM` ends when the user turns the gadget off. Otherwise it has a
deadline of one day, which only a hung disk reaches.

**A call that a turn-off or a quit waits for keeps its limit,** such as
`disable`. There the time of a `VACUUM` counts like any other, because
turning a gadget off and quitting Torchsnap may only take a limited time
(ADR 109).

## Consequences

- The gadget answers nothing while its `VACUUM` runs, since it handles one
  call at a time (ADR 107). A search waits for it in the first 500 ms of the
  call and leaves the gadget out after that, as with any long call.
- A `VACUUM` can't be stopped at every point. SQLite first copies the rows
  into a new database and then copies that back into the file. Turning the
  gadget off or quitting stops only the first step. In the second, the call
  ends, but the copying goes on in the background, and the gadget can't
  start again before it is done. The database stays intact either way.
- A gadget that runs one `VACUUM` after the other can stay in a call for as
  long as it likes, as only the time in between counts. The user can still
  turn it off.
- A `VACUUM` in the start of a gadget keeps its switch locked until it ends,
  and only quitting Torchsnap stops it (ADR 200).
