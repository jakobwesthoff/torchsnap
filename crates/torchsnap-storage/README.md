# torchsnap-storage

This crate is where Torchsnap keeps data on disk. It has two kinds of
storage: files named by a hash, and SQLite databases. The host uses both
for its own caches and stores, and every gadget with a database gets one
through this crate. You'll end up here when you change how a database is
opened or limited, or how stored files are laid out.

## How it fits together

`FileStorage` keeps files below a base directory. A file's path is
`<first two hex digits>/<full hash>.<ext>`, so no single directory grows
large. The key is a `StorageKey`, which wraps a blake3 hash in hex, so a
raw string can't stand in for one. The icon cache and the favicon store in
`torchsnap-gadget-services` use it, as does the built-in clipboard manager.

```rust
let files = FileStorage::new(base_dir);
let key = StorageKey::new(favicon_url);
files.store(&key, &image_bytes, "webp")?;
```

`SqlStorage` wraps one SQLite database for the host's own stores, such as
frecency and the website metadata cache. It opens the file in WAL mode and
runs the migrations it's given. Its API takes and returns `SqlValue`, so
callers never see `rusqlite` types.

```rust
let db = SqlStorage::open(db_path, schema::MIGRATIONS)?;
```

`GuestDatabase` is the database of a WASM gadget. A gadget sends whatever
SQL it likes, so its database needs guards the host's stores don't:

- The connection lives on a worker thread of its own. SQLite checks a
  deadline only at certain points, so a statement can run past it. The
  caller waits until the deadline or the gadget's abort, plus a short
  grace, and then gives the statement up. The database is not used again
  after that, and the worker ends when the statement does.
- `DatabaseLimits` sets how much SQLite memory the connection may hold, how
  large the file and the WAL may grow, and how much room the migrations get
  beyond that. `DatabaseLimits::GADGET` holds the defaults.
- SQLite's memory is counted per gadget. `guest_sql/alloc.rs` wraps
  SQLite's allocator and charges every allocation to the gadget whose
  worker made it.

A `GuestDatabase` also holds the gadget's blobs. A blob is content too large
for the gadget's memory, which the gadget stores under a key and reads back in
pieces. A slow read of a blob never costs the gadget its database, as a slow
statement can. Only the read stops, and the database stays usable.

Every connection, the host's included, is confined to its own database
file. The rules for that, and for what a gadget's SQL may use, live in
[`torchsnap-gadget-sql`](../../gadgets/gadget-sql/README.md).

## Making a change

To change a guard of gadget databases, start in `src/guest_sql/mod.rs`. The
memory accounting is in `guest_sql/alloc.rs` and the size bounds are in
`guest_sql/size.rs`.

To change how a gadget's blobs are written or read, start in
`guest_sql/blob.rs`. The tables behind them and their SQL are in
`torchsnap-gadget-sql`.

To change the limits a gadget's database gets, look at two places.
`DatabaseLimits::GADGET` here holds the defaults. The SQL capability in
`torchsnap-gadget-services` opens the database with them, and replaces
`max_bytes` with the size the gadget's manifest asks for.

To change the schema or the queries of a host store, go to the store
itself, frecency in `torchsnap-gadget-services` for example. This crate
only runs them.

## Tests

Most tests are unit tests next to the code, and
`just test-unit torchsnap-storage` runs them. Two more live in `tests/`:

- `sql_gadget_memory.rs` tests the memory accounting in a binary of its
  own, since the allocator wrapper is the same for the whole process.
  `just test-unit` doesn't run it, but
  `just test-affected torchsnap-storage` does.
- `batch_benchmark.rs` prints how fast a gadget's database takes rows. It
  asserts nothing and is ignored by default. Its header has the command to
  run it.

The `test-support` feature gives other crates' tests a few seams: a plain
connection to a database file, the size bounds of a gadget's connection,
and handles to watch a worker end or panic. Only dev-dependencies turn it
on.
