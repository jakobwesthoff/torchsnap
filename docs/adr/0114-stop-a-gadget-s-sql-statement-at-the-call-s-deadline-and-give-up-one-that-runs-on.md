# 114. Stop a gadget's SQL statement at the call's deadline and give up one that runs on

Date: 2026-11-20

## Status

Accepted

## Context

A gadget sends SQL to its own database, and the host, the part of Torchsnap
that runs the gadgets, runs it with SQLite (ADR 19). Each call of the host
into a gadget has a time limit (ADR 111). The time of a statement counts
towards it, so a statement has to end when the call's time is up.

SQLite can stop a statement, but it checks for that only at certain points:
at the end of a loop and when it returns a row. One long step in between
runs to its end, whatever the time. Such a step can be a single function
call. A `like` with a pattern of 50,000 characters over a value of 16 MiB
takes about 14 minutes, extrapolated from a measurement with shorter
values. SQLite runs in the host's process, and a thread of a process can't
be ended safely from outside.

## Decision

**A statement gets the deadline of the call that sent it.** When the time
is up, or when the user turns the gadget off, SQLite stops the statement at
its next check. The statement fails with an error that says why, and the
database stays usable.

Waiting counts as well. When another connection has locked the database, a
statement waits at most 5 seconds and never past its deadline.

**A statement that runs on is given up.** Each gadget's connection has a
thread of its own, and the call only waits for the answer. It waits until
the deadline, or until the user turns the gadget off, and 250 ms more. That
is enough for SQLite to stop a loop. Then the host gives the statement up:
the call ends, and the host does not use that connection again. A call that
ends this way at its deadline counts as a crash of the gadget (ADR 186).

The thread goes on until SQLite returns. Meanwhile the host does not open
the gadget's database again, as the gadget could otherwise add a second
such statement to the first. Settings show a note on the gadget as long as
the statement runs.

**A statement can only be so large.** SQLite translates a statement into a
program of simple instructions. A program without a loop has no point where
SQLite checks the time, so its length is the only thing that makes it end.
The host therefore allows at most 16,384 instructions and 1 MiB of SQL text
for each statement of a call.

**Large work runs under the same deadline.** Rebuilding a full-text index,
for example, takes longer the larger the database is. The gadget API has no
function of its own for it. A gadget that needs more time does it in a
migration, which has 5 minutes (ADR 117). Only a `VACUUM` has no time limit
(ADR 189).

## Consequences

- A statement that was given up keeps a processor core busy, holds its
  memory and may hold the lock on the database until it ends. In the worst
  case that takes weeks, as one statement can hold thousands of slow
  function calls. The gadget can't start before the statement ends or
  Torchsnap is started again. The rest of Torchsnap goes on.
- A process can be ended where a thread can't. The todo
  `01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md`
  plans to run a gadget's SQL in one.
- The host's own databases are not under these limits.
- Torchsnap also reads stored blobs itself. Such a read is never given up,
  so it can't cost a gadget its database (ADR 190).
