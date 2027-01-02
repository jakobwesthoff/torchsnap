# 20. Confine every SQL connection to its own database file

Date: 2026-03-27

## Status

Accepted

## Context

A gadget may send any SQL it likes to its database, and the host runs it
with SQLite (ADR 19). The host is the part of Torchsnap that runs the
gadgets, and SQLite is a library inside its process. So the SQL of a gadget
can reach further than the gadget's own database:

- The statement `ATTACH` opens any other SQLite file the user can access,
  and creates new ones. `VACUUM INTO` writes a copy of the database to any
  path.
- Some pragmas, which are SQLite's settings, hold for every connection of
  the process. One of them limits the memory of all databases together, so
  a tiny value would make every database in Torchsnap fail.
- SQLite keeps the table definitions and the search indexes in tables it
  reads back itself. SQL that writes those tables by hand could hand
  SQLite's parser crafted data, inside the host's process.

## Decision

The host confines every SQLite connection to its own database file, before
any SQL of a gadget runs on it. The rules are in
`gadgets/gadget-sql/src/confine.rs`:

- **No other database.** SQLite asks a function of the host, the
  authorizer, about each action of a statement before it runs the
  statement. The authorizer refuses every `ATTACH` and `DETACH`. The number
  of databases that may be attached is also set to zero, in case the
  authorizer should ever be missing.
- **No setting of the whole process.** The authorizer refuses the four
  pragmas whose effect goes beyond the connection.
- **No writes to SQLite's own structures.** SQLite's defensive mode is on,
  which refuses such writes.

The host's own databases get the same rules, as they are opened by the same
code and none of them needs more.

## Consequences

- A refused statement fails with an error. The connection and an open
  transaction stay usable. In a migration, one of the SQL files that set up
  a gadget's tables, the error keeps the gadget from starting.
- A plain `VACUUM`, which shrinks a database file, fails too, because SQLite
  attaches a temporary database for it. A gadget asks the host for one with
  `db.vacuum()` (ADR 189).
- There is no such way for the host's own databases, so their files never
  shrink. SQLite uses the freed space again for later writes.
- A gadget can still fill and query its search indexes in the usual way.
  Only the tables that SQLite keeps behind them are closed to writes.
