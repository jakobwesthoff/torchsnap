# Transaction task test gadget fixture

Test-only WASM gadget built on the gadget SDK. A settings action starts a
task under the key `held`; the host tests end it from outside and look at
the database from a connection of their own.

Settings actions:

- `hold`: the task begins a transaction with `SqlHandle::begin`, inserts a
  row into `items` and sleeps an hour before it commits.
- `hold-begin-statement`: the same with a `BEGIN IMMEDIATE` statement. The
  host cannot tie that transaction to the task, so only the end of the
  instance rolls it back.
- `cancel`: cancels the task `held`.
- `replace`: starts a task under the key `held` that ends at once, which
  replaces a running one.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
