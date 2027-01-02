# 119. Count SQLite's memory per gadget and stop a gadget that needs more than 128 MiB

Date: 2026-11-20

## Status

Accepted

## Context

A gadget has a limit for its own memory (ADR 112). But the SQL it sends runs
in the host, the part of Torchsnap that runs the gadgets, and SQLite takes
the memory for it there. A single statement can need a lot, for example to
sort many rows.

SQLite can limit its memory only for the whole process. With such a limit,
one gadget that uses it up would make the SQL of all others fail, and that
of Torchsnap itself.

## Decision

**The host counts SQLite's memory for each gadget, and each gadget may hold
128 MiB of it.** It puts an allocator of its own around the one of SQLite.
This allocator writes down for each block of memory which gadget it belongs
to. It knows that from the thread, as each gadget's database has a thread
of its own (ADR 114).

**A gadget that needs more is stopped.** SQLite gets no more memory, and
its statement fails. The host then ends the call like one past any other
limit, which counts as a crash of the gadget (ADR 186). When SQLite manages
without the refused memory, nothing happens.

The host's own databases are neither counted nor limited.

**Each connection keeps its own page cache.** SQLite holds parts of the
database in memory, and with one of its build options all connections share
that memory. A gadget at its limit could then take memory that still counts
for another. So SQLite is built without `SQLITE_ENABLE_MEMORY_MANAGEMENT`.

## Consequences

- The allocator has to be in place before SQLite starts, which happens when
  the first database of the process is opened. Every database is therefore
  opened through the same function, `open_confined` in `torchsnap-storage`.
  If SQLite was started before, no gadget's database opens.
- Each time SQLite takes and frees memory, it costs 6 to 7 ns more, about
  15 ns instead of 8 to 9 ns.
- The gadget SDK's fake of the database, which a gadget's tests use, has no
  memory limit.
