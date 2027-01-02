# 188. Overwrite deleted content in gadget databases

Date: 2026-12-30

## Status

Accepted

## Context

A gadget can keep its data in an SQLite database of its own. The clipboard
history, for example, stores there what the user has copied, and the user
can remove an entry again.

SQLite does not erase what it deletes. It only marks the space as free, and
the old content stays readable in the database file until SQLite uses that
space again. So a removed entry could still be read from the file. SQLite
has a setting against this, `secure_delete`. With it on, SQLite writes zeros
over the content it deletes.

The zeros cost time, as SQLite has to write the freed parts of the file. In
a measurement, deleting 20 MiB took 112 to 118 ms instead of 6 to 18 ms.
Deleting a short text took 0.4 ms either way.

## Decision

Every gadget database runs with `secure_delete` on. The host sets it when it
opens the database. A gadget can neither turn it off nor read it.

The gadget SDK has a fake of the database for a gadget's own tests. The fake
and the host set up their connections with the same function, `restrict` in
`gadgets/gadget-sql/`, so the setting is on in both.

The host also has databases of its own, such as the one that remembers which
results the user picks. They keep SQLite's default, so what the host deletes
there is not overwritten.

## Consequences

Deleting a lot of content takes longer, and that time counts against the
time limit of the gadget's call (ADR 111).

Deleted content can still be readable for a while:

- SQLite writes a change to a second file first, the write-ahead log, and
  copies it into the database file later. Until then the database file still
  holds the deleted content. The log can hold it even longer, until later
  changes write over it. Both end when the database closes or the gadget
  calls `db.vacuum()`, which rebuilds the database file.
- SQLite can leave a copy behind when it moves content around inside the
  file. The copy stays until SQLite rewrites that part or the gadget calls
  `db.vacuum()`.
- Content that a gadget deleted under Torchsnap 0.19.0-beta.1 or older was
  not overwritten. It stays until SQLite uses the space again or the gadget
  calls `db.vacuum()`.

Two places are not covered by the setting:

- Temporary tables are not overwritten.
- A gadget can have SQLite keep a full-text index, which makes the words of
  its texts searchable. SQLite stores such an index in several parts, and
  the words of a deleted row stay there until it merges those parts. A
  gadget that needs them gone at once turns on `secure-delete` for that
  index, an option of SQLite's full-text search. The clipboard history does
  this when the user removes an entry.
