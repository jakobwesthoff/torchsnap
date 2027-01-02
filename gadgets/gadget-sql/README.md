# torchsnap-gadget-sql

This crate holds the rules for a gadget's SQL: which pragmas and functions
a gadget may use, how much one statement may do, and how large its
database may grow. The host and the SDK's test harness both apply these
rules to their own SQLite connections, so a gadget's tests meet the same
rules the app keeps. Both also use this crate to store a gadget's blobs,
which are content too large for the gadget's memory. You'll end up here when
you change what a gadget may do with its database.

## How it fits together

No gadget links this crate. A gadget's SQL reaches the host through the
`sql-storage` import, and `torchsnap-storage` opens and runs the gadget's
database. The SDK's `testing` feature fakes that import over a local
SQLite, so a gadget's tests run without the host. Both sides call this
crate at the same points, so a rule you change here reaches both.

A gadget's connection gets two layers of rules. `confine` comes first and
is what every connection of `torchsnap-storage` gets: no attached
databases, no pragmas that reach the whole process, and SQLite's defensive
mode. `restrict` then adds what only a gadget's connection gets: the
pragma and function allowlists of `policy`, replacements for the functions
a gadget may not call (`overrides`) and a limit on how deep triggers may
nest. It also turns on `secure_delete`, so SQLite overwrites what the gadget
deletes.

After the open, both sides run a gadget's work through the same
functions. `migrate::run` runs its migrations, `statement::prepare_one`
prepares the one statement of a call, `batch` runs a statement over many
rows and keeps the rules for a transaction the gadget holds, and `vacuum`
runs the VACUUM the host does on the gadget's behalf. `failure::classify`
decides how a failed statement reads to the gadget.

The `blob` module stores each blob under a key in the gadget's own
database, so it commits together with the gadget's rows. Its tables belong
to the host. A gadget's SQL can't use them, and `policy` refuses every name
that starts with `torchsnap_blob`.

The crate is empty on WebAssembly. Its dependencies are for native
targets only, so a check of the whole gadgets workspace for
`wasm32-wasip2` builds no SQLite.

## Making a change

Most modules open with a comment on the SQLite behaviour their rules
guard against. It's worth reading that before you loosen a rule, since
several rules close a gap that isn't obvious from the code alone.

To let a gadget call an SQLite function, add it to `ALLOWED_FUNCTIONS` in
`src/policy.rs`. The list is grouped by how a function's time grows with
its arguments, which matters because nothing interrupts a single function
call. To refuse a function on purpose, add it to `DENIED_FUNCTIONS` with
its reason:

```rust
("load_extension", "loads native code"),
```

The pragmas a gadget may use are in the same file, in three lists:
settings it may change, pragmas that read the schema, and settings it may
only read. `pragma_allowed` adds a few special cases. Any other pragma is
refused.

To change how much one statement or migration may do, look in
`src/limits.rs`. The column limit is the exception: it comes from
`torchsnap_gadget_ui::limits`, where the host's other sizes for a gadget's
calls live.

## Tests

The tests live under `src/`, next to the modules, and
`just test-gadget gadget-sql` runs them. The gadgets workspace builds for
`wasm32-wasip2` by default, and the recipe runs the tests on your
machine's own target instead.

The host's tests and the SDK's fake also share one table of blob calls and
their answers, `src/blob_cases.rs`. When a blob call changes, add or change
its case there, so both sides keep answering alike.

Every function SQLite lists must be in exactly one of the two function
lists. A test checks this, so when an SQLite update brings a new
function, the tests fail until you decide on it. The gadgets workspace and
the root workspace each have their own lockfile, so the check runs twice:
here for the SQLite the SDK's fake uses, and in `torchsnap-storage` for
the host's. `just test-affected torchsnap-storage` runs the host side,
together with every crate above it.

## Further reading

- The header comments of `src/confine.rs`, `src/policy.rs` and
  `src/overrides.rs` explain why each layer of rules exists.
- [torchsnap-storage](../../crates/torchsnap-storage/README.md) holds the
  host's side: the gadget's database, its worker thread and its limits.
- [ADR 188](../../docs/adr/0188-overwrite-deleted-content-in-gadget-databases.md)
  says where deleted content can still remain for a while.
- `gadgets/gadget-sdk/src/testing/host.rs` is the SDK's fake, which opens
  its connection with the same steps.
