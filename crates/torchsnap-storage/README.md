# torchsnap-storage

Two kinds of storage for the host and for gadgets: sharded files keyed by
hash, and SQLite databases.

## How it works

`FileStorage` keeps blobs below a base directory in a two-level layout,
`<2-hex-prefix>/<full-hash>.<ext>`, so no directory grows flat. A
`StorageKey` wraps a blake3 hex hash, so a raw string cannot stand in for a
key.

`SqlStorage` wraps one SQLite database with WAL pragmas and migrations. Its
API speaks `SqlValue`, so callers do not see `rusqlite` types. Every
connection is confined to its own database file (`torchsnap_gadget_sql`
holds the rules).

`GuestDatabase` is a gadget's database. SQLite looks at a deadline or an
interrupt only at the bottom of a loop or when it returns a row, so the
connection lives on a worker thread of its own. A call waits for the answer
until the statement's deadline or the gadget's abort, plus a short grace.
A statement still running then is given up: the call ends and the worker
ends when the statement does. `DatabaseLimits` sets the memory budget, the
file size, the WAL limit and the room for migrations. `guest_sql::alloc`
charges SQLite's memory to the gadget that allocated it.

## Getting started

1. Open a host database with its migrations.

   ```rust
   let sql = SqlStorage::open(db_path, schema::MIGRATIONS)?;
   ```

2. Store a blob under a key derived from its identity.

   ```rust
   let files = FileStorage::new(data_dir.join("files"));
   let key = StorageKey::new(&pane.id);
   files.store(&key, &webp_bytes, ICON_EXT)?;
   ```

3. Hand a gadget its own database with `GuestDatabase::open`, its limits
   from `DatabaseLimits::GADGET` and a different `max_bytes` where the
   manifest asks for one.

   ```rust
   crate::storage::DatabaseLimits {
       max_bytes: self.max_bytes,
       ..crate::storage::DatabaseLimits::GADGET
   }
   ```

The `test-support` feature adds a plain connection to a database file, the
size bounds on a gadget's connection and handles to watch a worker end or
panic. Only dev-dependencies enable it.
