# 117. Run a gadget's migrations in one transaction before the gadget starts

Date: 2026-11-20

## Status

Accepted

## Context

A gadget describes the tables of its database in migrations. These are SQL
files in its package that run in the order its manifest names them (ADR 19).
A new version of the gadget may bring further ones. The host, the part of
Torchsnap that runs the gadgets, remembers in the database how many of them
have run, so that it runs each of them once.

A migration can fail or take long, for example when it converts many rows.
If it stopped in the middle, half of its changes could stay in the database
without the migration counting as run. The next start would then make them
again.

## Decision

**The host runs all pending migrations in one transaction.** When one fails,
SQLite undoes the changes of all of them, and the next start tries again
from the same state. The new count is part of the same transaction.

So that this holds, a migration can't begin or end a transaction itself.
The host refuses `BEGIN`, `COMMIT`, `END` and `ROLLBACK` there. Savepoints,
which mark a place inside a transaction to go back to, work.

**Migrations run when the gadget starts, before any of its own code.** A
gadget that is turned off doesn't open its database, and a long migration
doesn't hold up the start of Torchsnap. When a migration fails, the gadget
does not start.

**Migrations have 5 minutes.** That is more than any call into a gadget
gets (ADR 111). Otherwise they run under the same rules as the gadget's other
SQL, except that a statement may be larger: 32 MiB of text and 32,768 of
SQLite's instructions (ADR 114). So a migration can fill a table with about
16,000 rows in one `INSERT`.

The host looks at the time before each statement of a file, as SQLite does
not check it in a statement without a loop. Otherwise a file with many such
statements would run to its end.

## Consequences

- Only the time limit or quitting Torchsnap stops the migrations. Until
  then the gadget's switch is locked (ADR 200). The gadget's console says
  that they still run.
- Work that needs longer than 5 minutes does not fit into a migration.
- The count is in SQLite's pragma `user_version`, which a gadget may set as
  well (ADR 115). A gadget that uses it for something else makes Torchsnap
  run migrations again, skip some or refuse to open the database.
- A database that ran more migrations than the gadget's manifest names does
  not open. So a gadget can't go back to an older version with fewer
  migrations.
- The gadget SDK's fake of the database runs the migrations with the same
  code, `gadgets/gadget-sql/src/migrate.rs`, but without a time limit.
