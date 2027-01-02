# 203. Let a query return 64 MiB and hold a single value to 16 MiB

Date: 2026-12-31

## Status

Accepted

## Context

A gadget sends SQL to its own database, and the host, the part of Torchsnap
that runs the gadgets, runs it (ADR 19). The host collects all rows of a
query in its memory and then hands them to the gadget in one piece. So
there has to be a limit for the size of a result.

The size of a single value, such as one text, needs a limit too, but for
another reason. A larger result costs memory. A longer value also costs
time: functions such as `like` or `trim` take longer the longer the value
is they work on, and no deadline can stop a single call of them (ADR 114).

## Decision

**A query returns at most 64 MiB.** The host counts the memory the result
takes: the length of each text and blob, and a fixed amount for every value
and every row. It looks at the size of a row before it copies the row, and
a result that gets too large fails with an error.

**A single value has at most 16 MiB.** This holds for every value that a
statement writes, reads or calculates.

## Consequences

- One result can take a quarter of a gadget's memory of 256 MiB (ADR 112).
  The host holds as much while it hands the rows over.
- Larger content doesn't fit into a column. A gadget stores it as a blob
  (ADR 190).
