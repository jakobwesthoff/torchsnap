# 117. Overwrite deleted content in gadget databases

Date: 2026-12-30

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

## Context

SQLite leaves deleted content in the database file until it uses the space
again. What a gadget deletes, such as an entry of a history that the user
removes, therefore stays readable in the file. With `PRAGMA secure_delete = ON`
SQLite writes zeros over deleted content.

Deleting takes longer with it, as SQLite writes the freed pages. In a
measurement with Python's SQLite, deleting 20 MiB took 112 to 118 ms instead
of 6 to 18 ms, and deleting a short text stayed at 0.4 ms.

## Decision

**Every gadget database runs with `secure_delete` on.**
`torchsnap_gadget_sql::restrict` sets it before the gadget's authorizer goes
on. The host and the SDK's SQL fake call that function, so both have it. A
gadget can neither switch it off nor read it, as the allowlists refuse the
pragma.

The host's own databases keep SQLite's default.

## Consequences

What a gadget deletes is overwritten with zeros, with these limits:

- SQLite writes changes to a separate file first, the write-ahead log (WAL),
  and copies them into the database file later, at a checkpoint. Until then
  the database file still holds the deleted content. The WAL can hold it
  longer, until SQLite writes over that part of it. The database closing or
  a `VACUUM` ends both.
- SQLite can leave a copy of content behind when it reorganises a page. Such a
  copy can stay until that page is rewritten or a `VACUUM` runs.
- What was deleted before the database ran with `secure_delete` stays in the
  file until SQLite uses the space again or a `VACUUM` runs.
- Temporary tables are not covered.
- A full-text index keeps deleted words until it merges them away. A gadget
  that needs them gone at once switches on FTS5's own `secure-delete` for that
  index.

A delete of a lot of content takes longer, and its time counts against the
call's time limit like any other statement.
