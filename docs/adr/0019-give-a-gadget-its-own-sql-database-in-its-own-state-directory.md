# 19. Give a gadget its own SQL database in its own state directory

Date: 2026-03-27

## Status

Accepted

## Context

Many gadgets have to remember something: the calculator its past
calculations, the clipboard history what the user copied. A gadget that is
turned off and on again starts from nothing (ADR 34), so whatever should
outlive that has to be stored on disk.

A history is searched, sorted and read page by page. A key-value store,
which only finds a value by its key, can't do that. A database that answers
SQL queries can.

A gadget is a WASM component. It runs apart from the host, which is the
part of Torchsnap that runs the gadgets, and only exchanges plain values
with it, such as numbers and texts. And no gadget may read or change the
data of another.

## Decision

**A gadget that asks for storage gets one SQLite database of its own.** It
asks with a table in its manifest, the TOML file that describes the gadget:

```toml
[storage.sql]
migrations = ["migrations/001_init.sql"]
```

Migrations are SQL files in the gadget's package that create its tables and
change them in later versions. The host runs each of them once (ADR 117). A
gadget without `[storage.sql]` gets no database file.

**The database lies in the gadget's state directory.** That is
`gadget-home/<gadget id>/` in Torchsnap's data directory, and the database
is `sql/storage.sqlite3` in it. The host works out the path from the gadget
id, and no call of the gadget names a file. After the user uninstalls the
gadget, the host deletes the whole directory at the next start (ADR 37).

**The gadget sends SQL, and the host runs it.** The host creates the file,
opens it with the same settings for every gadget and keeps the connection.
The gadget calls the interface `sql-storage` with a statement and its
parameters, and gets rows of plain values back.

SQL itself can name other files, so the host also confines the connection
to this one database (ADR 20).

## Consequences

- A gadget has exactly one database. Everything it wants to keep goes in
  there, large content as blobs (ADR 190). The gadget API has no interface
  for writing files.
- Two gadgets can't share data through their databases.
- SQLite files of Torchsnap end in `.sqlite3`, those of the host's own
  databases too.
