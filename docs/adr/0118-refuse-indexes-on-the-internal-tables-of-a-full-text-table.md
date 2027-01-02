# 118. Refuse indexes on the internal tables of a full-text table

Date: 2026-11-20

## Status

Accepted

## Context

A gadget can have SQLite make its texts searchable. It creates a full-text
table for that, for example one named `notes`. SQLite keeps the search index
of such a table in further tables that it creates itself and names after it,
such as `notes_data`. These are its internal tables.

SQLite lets a gadget put an index of its own on an internal table. If that
index is on a calculated value, a rebuild of the full-text table never ends
with FTS5, one of SQLite's kinds of full-text tables. SQLite calls itself
again and again until the memory for its calls, the stack, is used up.
SQLite runs in Torchsnap's process, so this crashes the whole app. A larger
stack doesn't help. The crash also comes with one of 256 MiB.

## Decision

**A gadget can't create an index on an internal table of a full-text
table.** The statement fails before it runs, in a call and in a migration.

This check alone is not enough, as there are other ways to such an index.
A gadget can, for example, create a normal table with an index first and
then rename a full-text table so that the normal table becomes one of its
internal tables.

**So the host also looks at the result.** After each statement of a gadget
that changed the tables, and after each statement of a migration, it goes
through all indexes of the database. When one is on an internal table, the
statement fails, and the host does not use the database connection any more.
The same look happens each time the database is opened, and a database with
such an index does not open.

This way, the host doesn't need a complete list of the ways to get there.
The second check covers triggers on internal tables as well.

## Consequences

- A gadget that takes such a detour in a call can lose its database for
  good. Once the index is saved there, the gadget doesn't start any more,
  and its console names the index. A migration is undone instead.
- Only tables that belong to a full-text table are protected. A gadget may
  have a table `notes_data` with an index as long as it has no full-text
  table `notes`.
- The internal tables are recognised by their names, which are listed in
  `gadgets/gadget-sql/src/internal_index.rs`. When a new SQLite version adds
  one, it has to be added there.
