# 10. Give every gadget its own SQL database and file storage, confined to its own state directory

Date: 2026-03-27

## Status

Accepted

Amended by [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md): a gadget starts from fresh state each time it is turned on, so what has to outlive that belongs in its database.

Amended by [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md): a gadget's SQL has limits on time, memory, result size and file size, and only listed pragmas and functions run.

Amended by [59. Give gadgets batch statements, transactions and file readers](0059-give-gadgets-batch-statements-transactions-and-file-readers.md): `sql-storage` gets `execute-batch` and a `transaction` that the host rolls back when the gadget drops it.

Amended by [117. Overwrite deleted content in gadget databases](0117-overwrite-deleted-content-in-gadget-databases.md): deleted content in a gadget's database is overwritten with zeros.

Amended by [119. Store blobs in a gadget's database](0119-store-blobs-in-a-gadget-s-database.md): a gadget can store large binary content in its database, as blobs in tables of the host.

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the clipboard history is a gadget with a database of its own, and the host keeps no store for it.

## Context

Gadgets need persistent storage. A history needs filtered, sorted and
paginated queries, which a key-value store cannot give. Binary data such as
icons and images does not belong in SQLite. Gadgets must not read or change
each other's data, and a gadget runs as WebAssembly, so the storage API
crosses the component boundary with serialisable values only. SQLite runs
inside the host process, so SQL a gadget writes can reach beyond its own
database unless the connection is confined.

## Decision

**Two independent primitives, scoped by gadget id.** `torchsnap-storage` has
`SqlStorage` for structured data and `FileStorage` for blobs. A gadget's state
lives below `<app_data_dir>/gadget-home/<gadget-id>/` (ADR 9), and removing
the gadget removes that tree. The host itself uses the same two primitives
for its own stores, such as frecency, the website metadata cache and the
clipboard history.

**`SqlStorage`** wraps one SQLite database behind `SqlValue`, so callers see
no `rusqlite` type. The host creates the directory, opens the connection with
uniform settings (WAL journal mode, busy timeout) and runs the migrations
before it hands the storage to the gadget. A gadget never gets a raw
connection. The engine is `rusqlite` with `rusqlite_migration`, and each
migration runs at most once.

**A gadget declares its database in the manifest.** `[storage.sql]` lists the
migrations as file paths relative to the gadget's root, such as
`migrations/001_init.sql`. A path outside the gadget's root refuses the
manifest. A gadget without `[storage.sql]` gets no database file. The database file is
`sql/storage.sqlite3` below the gadget's state directory. SQLite files use the extension `.sqlite3`.

**The WIT interface `sql-storage`** has the resource `sql-handle` with
`execute`, `execute-batch`, `begin`, `query` and `vacuum` (batches and
transactions are ADR 59), and the function `connection` that returns a
handle. Values are `sql-value`, which mirrors SQLite's five storage classes
(`null`, `integer`, `real`, `text`, `blob`). Errors are `sql-error`. One
database per gadget.

**`FileStorage`** keeps blobs below a base directory in the layout
`<2-hex-prefix>/<full-hash>.<ext>`, so no directory grows flat. A
`StorageKey` wraps a blake3 hex hash and is the only key type, so a raw string
cannot stand in for a key. `store`, `load`, `delete`, `metadata` and
`entries` are its operations, and `scoped` makes a storage for a
subdirectory. `FileStorage` does not interpret the bytes or decide when to
invalidate: caches such as `IconCache` and the favicon store sit on top of it
and set their own policy.

**Every SQL connection is confined to its own database file,** before any
migration runs (`torchsnap-gadget-sql`, `confine.rs`):

- A SQLite authorizer denies every attach and every detach. It matches the
  raw action codes `SQLITE_ATTACH` and `SQLITE_DETACH`, since an attach whose
  file name is a bound parameter or an expression is reported as an unknown
  action.
- `SQLITE_LIMIT_ATTACHED` is 0, so no database can be attached even without
  the authorizer.
- The authorizer also denies the pragmas `temp_store_directory`,
  `data_store_directory`, `soft_heap_limit` and `hard_heap_limit`, matched
  case-insensitively. They set state shared by every connection of the
  process.
- `SQLITE_DBCONFIG_DEFENSIVE` is on. SQLite parses the database inside the
  host process, and statements that write the structures it parses by hand
  (the schema table through `writable_schema`, the shadow tables of FTS and
  R*Tree indexes) would hand that parser crafted input. Defensive mode
  refuses those writes, `journal_mode = OFF` and `schema_version = N`.

A denied statement fails to prepare and returns an error. The connection and
an open transaction stay usable. A gadget's own `VACUUM` fails because SQLite
attaches a transient database for it. A gadget asks the host with
`sql-handle.vacuum` (ADR 45), and `VACUUM INTO`, a gadget's own `ATTACH` and
the host's stores stay as above.

## Consequences

- Gadget SQL and migrations cannot attach, detach or `VACUUM INTO`, nor read
  or set the four process-wide pragmas. A migration that does fails the
  gadget's enable.
- Gadget SQL cannot edit `sqlite_schema` or write FTS and R*Tree shadow
  tables directly. Writes through the index tables themselves work.
- The host's own databases cannot be vacuumed. `auto_vacuum` cannot be turned
  on for them either, since `SqlStorage::open` sets `journal_mode = wal`
  before migrations run, which writes the database header with auto-vacuum
  off. Freed pages are reused for later writes and the files do not shrink.
