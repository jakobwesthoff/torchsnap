# SQL Transaction Test Gadget Fixture

Test-only WASM gadget that opens an SQL transaction and leaves it open,
the way a gadget does whose call is stopped between its `BEGIN` and its
`COMMIT`. The bridge tests use it to check that the host rolls back what
an instance left open when the instance ends: after a crash, a disable
and a failed enable.

- `execute("open")` runs `BEGIN` and an insert into `items` and returns.
- `execute("open-and-trap")` does the same and then panics, which traps.
- `enable()` does the same and fails when the table `control` holds the
  row `fail-enable`. It deletes the row first, so the next enable runs.
- `handle-message("begin")` runs `BEGIN` and `ROLLBACK` and returns the
  error of the `BEGIN`, such as "cannot start a transaction within a
  transaction".
- `handle-message("count")` answers the number of rows in `items`.
- `handle-message("run")` runs the payload as a query and answers the
  number of rows it returned, or the error.

## Rebuilding

Rebuilt by `just build-test-fixtures`. See `../minimal-gadget/README.md`
for when fixtures must be rebuilt and why the `.wasm` artifact is
committed.
