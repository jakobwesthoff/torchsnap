# 116. Bound the size of a gadget's database and let the manifest raise the bound

Date: 2026-11-20

## Status

Accepted

## Context

A gadget keeps its data in a database of its own (ADR 19). Without a bound,
that file could grow until the disk is full.

Some gadgets store a lot. The dictionary asks for 512 MiB, and the clipboard
history, which also keeps the pictures the user copied, for 4 GiB.

## Decision

**A gadget's database may grow to 256 MiB, or to the size its manifest
names.** The manifest is the TOML file that describes the gadget:

```toml
[storage.sql]
max-size = "512 MiB"
```

More than 4 GiB is not possible. A larger value counts as 4 GiB and gives a
warning in the gadget's console, so the gadget still works.

**The user sees a changed bound.** The review before an install names every
bound other than 256 MiB. An update that raises the bound counts as a
changed permission, one that lowers it does not.

**Temporary tables get the same room again.** SQLite keeps them in a file
of their own, so they have a bound of their own of the same size.

**A full database can still be updated.** An update of the gadget may bring
migrations, SQL files that change its tables. Without room for them the
gadget could not start any more. So while migrations run, the database may
grow by 16 MiB beyond its bound, or beyond its size if it is already larger
than the bound. What they add stays.

## Consequences

- A write that finds no room fails with "database or disk is full", the
  error SQLite also gives for a full disk. The gadget goes on. But for many
  writes, SQLite also rolls back the whole open transaction, which ADR 145
  deals with.
- With a full-text index of the kind FTS5 the writes can succeed and only
  the commit fails, as SQLite writes the index then.
- Deleting rows makes room for new ones, but the file shrinks only with a
  `VACUUM` (ADR 189).
- Deleting from a full-text index needs room itself, as SQLite notes each
  deletion in the index. At the bound, deleting many rows fails. Dropping
  the whole table works.
- When an update lowers the bound below the size of the database, the data
  stays. Reading works, and writes that need room fail. The host says so in
  the gadget's console.
- The database can take more space on disk than its bound. The write-ahead
  log, a second file that SQLite writes changes to first, is not counted.
  SQLite cuts it back to 16 MiB once its content is in the database. The
  files SQLite uses to sort a large result have no bound either, as long as
  the statement runs.
