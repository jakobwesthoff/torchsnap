---
title: "Add an in-memory constructor to SqlStorage for tests"
kind: refactor
component: backend
status: needs-discussion
origin: implementation
tags: [testing]
---
# Add an in-memory constructor to SqlStorage for tests

`SqlStorage` in `crates/torchsnap-storage/src/sql_storage.rs` has only a file-backed constructor, so every test that needs a throwaway database has to manage a file path and its lifetime. This was found during the interface-gate flake fix (commit `db485ed`), where the wrong pattern was the easy one. The design below is sketched but not yet decided.

Scope: `crates/torchsnap-storage/src/sql_storage.rs`, plus optional migration
of test helpers across the crate. This is a test-ergonomics and
test-speed change; no production behaviour changes.

## Measured value (2026-11-25)

The `sql_storage_tests` module (65 tests) writes 0.03 GB per run of the
unit tests of `torchsnap-storage` (0.02 GB after the settings and compile
cache changes of the same day), 2 % of what all tests of the workspace write
per run. That is the whole saving of converting those tests, so the todo
is a test-ergonomics change first. Its `guest_sql` neighbours stay on disk:
their tests assert on file size and WAL bounds.

## Background

`SqlStorage` (`crates/torchsnap-storage/src/sql_storage.rs`) has
two file-backed constructors, `open` and `open_bounded` (a gadget's
migrations under statement bounds), both thin wrappers around the
private `open_with`:

```rust
pub fn open(db_path: PathBuf, migrations: &[&str]) -> Result<Self>
```

[A cleanup planned on 2026-12-26](01MAT2912N88W7VTMB9AQB4PQ1-remove-the-bounded-half-of-sqlstorage-and-keep-the-statement-bounds.md) removes `open_bounded`, which only tests call, and folds `open_with` into `open`. If it has landed, split the body of `open` instead: one function that takes a connection and applies the settings, the confinement and the migrations, called by `open` and `open_in_memory`.

Every test that needs storage must therefore create a real file. The
established pattern is a `tempfile::tempdir()` whose `TempDir` the test
keeps alive, as in `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs` and
`crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`. There are 27 `SqlStorage::open(` call
sites in `crates/` (counted 2026-12-05; 30 on 2026-12-01), the majority in test modules.

The gadget SDK's test harness already does what this todo proposes for
the host: its fake `sql-storage` opens `rusqlite::Connection::open_in_memory()`
per test thread (`gadgets/gadget-sdk/src/testing/host.rs`).

This surfaced while fixing a flaky test. `crates/torchsnap-gadget-runtime/src/interface_gate_tests.rs`
`full_caps()` skipped the tempdir pattern and hardcoded one shared path
in the system temp dir, so five parallel tests raced to create the same
file and intermittently failed with "database is locked". Fixed in
`db485ed` by returning a `TempDir` from `full_caps()`.

The flake is resolved, so this todo is not a bug fix. The point is that
the API made the wrong thing the easy thing: a caller who wants a
throwaway database has to think about file paths, directory lifetime,
and cross-test collisions, none of which the test actually cares about.

## Why an in-memory constructor is the right shape

For a test that only needs a schema and a few rows, SQLite's
`:memory:` database is the natural fit: no filesystem, no cleanup, no
possibility of two tests colliding on a path, and faster.

Verified against SQLite 3.53.2, which the project shipped then (rusqlite 0.40
with `bundled`; it is 0.43 with SQLite 3.54.1 since 2026-12-26), by probing
through the real code rather than the system `sqlite3` CLI, which is a
different build:

- `configure_connection` (`crates/torchsnap-storage/src/sql_storage.rs`) ran **unchanged**
  against an in-memory connection and returned `Ok(())`. No branch was
  needed for the pragma block. This was probed before ADR 0010; the
  file-backed `open` now also calls `open_confined(&db_path)`, which
  applies the confinement rules of `torchsnap_gadget_sql::confine`
  (denied `ATTACH`/`DETACH`/`VACUUM`, process-wide pragmas, defensive
  mode, `set_limit`), which the new constructor has to apply too.
  Re-probe both against `:memory:` first.
- `journal_mode = wal` is not an error on an in-memory database; it
  resolves to `memory`. This matters because a naive expectation would
  be that WAL is rejected and the constructor needs a separate pragma
  path. It does not.
- `foreign_keys = on` and `busy_timeout` both apply normally. Foreign
  keys matter: the clipboard schema relies on `ON DELETE CASCADE` for
  FTS index cleanup, so a test database that silently lost FK
  enforcement would be worse than useless.

## Proposal

```rust
/// Open an in-memory database and run `migrations` against it.
///
/// The database lives only as long as the returned `SqlStorage` and is
/// never written to disk. Intended for tests.
pub fn open_in_memory(migrations: &[&str]) -> Result<Self>
```

Implementation is `open_with` with `Connection::open_in_memory()`
substituted for `Connection::open(&db_path)` and the `create_dir_all`
step skipped; `configure_connection`, the `torchsnap_gadget_sql::confine`
rules (as applied by `open_confined`) and the
`rusqlite_migration` run are identical. `open_with` is already the one
shared helper of the file-backed constructors; give it the connection
(or a source for it) rather than duplicating its body, so the
constructors cannot drift on pragma or migration handling.

Open questions to settle before implementing:

1. **Should it be `#[cfg(test)]`?** Arguments both ways. Gating it to
   test builds keeps the production API surface minimal and makes the
   intent unambiguous. Leaving it public costs nothing at runtime and
   would let gadget-host code use an ephemeral database if a use case
   ever appears. Recommendation: `#[cfg(any(test, feature = "..."))]`
   is over-engineering for now. Start with plain `pub` and a doc
   comment saying it is for tests, or `#[cfg(test)]` if the API
   guidelines argument wins. Decide, do not leave it accidental.
2. **Does each in-memory connection need to be distinct?** Plain
   `:memory:` gives every connection its own private database, which is
   what tests want. Shared-cache URIs (`file:name?mode=memory&cache=shared`)
   do the opposite and would reintroduce exactly the cross-test
   collision this is meant to eliminate. Do not use them without a
   concrete reason.
3. **`SqlStorage` holds `conn: Mutex<Connection>`.** Confirm nothing in
   the type assumes a persistent path (it does not appear to: there is
   no stored `db_path` field), so no struct change is needed.

## Migration of existing tests

Optional and incremental; the constructor is useful even if nothing is
migrated on day one.

Candidates, in rough order of benefit:

- `crates/torchsnap-gadget-runtime/src/interface_gate_tests.rs` `full_caps()`: the motivating case. Would
  drop the `TempDir` from the return type entirely and revert the
  signature back to `fn full_caps() -> ProvisionedCaps`, removing the
  `let (caps, _dir) = ...` noise from five call sites.
- `crates/torchsnap-gadget-services/src/caps/sql_storage.rs` tests: three call sites, all throwaway
  schemas.
- `crates/torchsnap-storage/src/sql_storage.rs` own tests: eight call sites.
- `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`, `crates/torchsnap-gadget-services/src/network/website_metadata/cache.rs`,
  `crates/torchsnap-gadget-runtime/src/bridge/mod.rs`: check each; some may deliberately test on-disk
  behaviour.

**Do not migrate blindly.** Any test that asserts something about
persistence, file layout, WAL files, or reopening a database must keep
using a real file. Grep for tests that call `open()` twice on the same
path before converting anything.

`crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs` is a deliberate keep-on-disk case: its
18 integration tests exercise FTS5 triggers and `ON DELETE CASCADE`
against the production schema, and while those would work in memory,
the suite is also the closest thing to a regression harness for real
database behaviour. Converting it buys little and removes fidelity.

## Test coverage

For the constructor itself, in `crates/torchsnap-storage/src/sql_storage.rs` tests:

- Migrations run: a table created by a migration exists afterwards.
- Multiple migrations apply in order and each runs once.
- `foreign_keys` is actually on: insert a child row referencing a
  missing parent and assert it fails. This is the pragma most likely to
  regress silently and the one the clipboard schema depends on.
- Two `open_in_memory` calls produce genuinely independent databases:
  write to one, assert the other does not see it. This is the guard
  against someone later "optimising" it into a shared-cache URI.
- The storage is usable through the normal API surface: `execute`,
  `query_map`, and `transaction` all work, including a rollback.

For any migrated test: no new assertions needed, but run the affected
suites under `--test-threads=16` a few times, since the whole point is
concurrency safety. The interface-gate flake needed 16 threads *and* a
missing file to show up at 5 failures in 15 runs; a single green run
proves nothing.

## Documentation

- `CHANGELOG.md` entry.
- Rustdoc on the new constructor stating it is for tests and that the
  database is per-connection and non-persistent.
- If the tempdir-vs-memory choice is worth guidance for future tests,
  a short note in the module header of `crates/torchsnap-storage/src/sql_storage.rs`
  is enough. No ADR: this is an additive test helper, not an
  architectural commitment.
