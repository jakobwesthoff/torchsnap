# 55. Run an FTS5 rebuild in a gadget call under the call's time limit

Date: 2026-12-02

## Status

Accepted

Amends [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

## Context

ADR 45 gave the statement `INSERT INTO t(t) VALUES('rebuild')` a time of its
own in the calls of `enable`, `query.describe`, `update` and `stats`: 5
minutes in all, outside the call's limit and counted neither against its
ceiling nor against the guest time. To grant that time safely the host read
the statement text and checked the schema of the table it named, so that the
same text could not run other SQL for 5 minutes. The check covered the name
twice, the literal `'rebuild'`, the table's content, foreign keys onto shadow
tables and indexes and triggers on them. It took a module of 495 lines in
`torchsnap-gadget-sql`, a second clock in the call budget that fed into the
ceiling, a separate stop message, and a rebuild clause in the slow-call text.

No gadget sends the statement. The native clipboard gadget and the emoji
picker use full-text tables, and neither rebuilds one. A migration already
gets the same 5 minutes (`LONG_SQL_TIMEOUT`) for work that grows with the
database. `db.vacuum()` also grows with the database and runs under the
call's time limit like a statement.

## Decision

The grant is removed. A rebuild runs as any statement of the call and under
its time limit. A statement that outlasts the limit is given up like any
other, and the text of that failure says that work which grows with the
database, such as the rebuild of a large full-text index, belongs in a
migration.

The text recognition and the schema checks (`torchsnap_gadget_sql::rebuild`),
the rebuild time of the call budget, `GuestLimits::rebuild` and `rebuild_for`,
the rebuild arms of the SQL import, of the stop message and of the slow-call
text go with it. `SlowCallReport::slow` no longer carries a rebuild time.
The WIT doc of `sql-error` no longer names a rebuild that used up its time.

Kept: the refusal of an index or a trigger on an internal table of a
full-text table. It protects the process from a stack overflow that any
rebuild, a migration's included, can trigger, and does not depend on the
grant.

A host call that rebuilds an index (`rebuild-index(table)`) is not built.
It is to be added when a gadget needs it.

## Consequences

- A gadget can no longer rebuild a very large FTS5 index from `update` or
  `stats` beyond the call's limit. It does so in a migration or in pieces.
- A call that runs a rebuild is stopped by the same limit as any other call.
  The "FTS5 rebuilds" paragraph of ADR 45, and its mentions in "Slow calls"
  and "Time in the host", no longer describe the host. The measured rebuild
  times in ADR 45 remain as measurements.
- Every rule about gadget SQL stops needing a check against a second time
  path.
- The change removes a clause from a WIT doc comment, not a type or a
  function, so a gadget built for the earlier API loads as before.
