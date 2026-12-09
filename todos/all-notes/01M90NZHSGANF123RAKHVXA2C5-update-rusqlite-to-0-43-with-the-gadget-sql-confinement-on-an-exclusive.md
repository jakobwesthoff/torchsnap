---
title: "Update rusqlite to 0.43 with the gadget SQL confinement on an exclusive connection"
kind: refactor
component: gadget-host
origin: implementation
tags: [dependencies, gpui-rewrite]
---
# Update rusqlite to 0.43 with the gadget SQL confinement on an exclusive connection

The dependency check of 2026-12-04 kept rusqlite at 0.40.2 and rusqlite_migration at 2.6.0 (newest: 0.43.0 and 2.9.0; rusqlite_migration 2.7, 2.8 and 2.9 need rusqlite 0.41, 0.42 and 0.43). Jakob asked for a todo for every kept-back update that is possible but needs work (asqr round 197).

## Why it needs work

From rusqlite 0.41 on, `Connection::authorizer` and `Connection::progress_handler` take `&mut self` (E0596 at nine sites in `gadgets/gadget-sql/src`). The SQL confinement installs both on a shared connection today. What changes:

- The public API of `torchsnap-gadget-sql`: `restrict`, `confine_connection`, `vacuum`, `size::as_host` and `migrate::run` take `&mut Connection`.
- `BoundsGuard` in `torchsnap-storage` owns the `&mut Connection` and lends it through `Deref`/`DerefMut`.
- About 60 test call sites.
- The gadget SDK's SQL fake (`gadgets/gadget-sdk/src/testing/host.rs`, `manifest.rs`) shares an `Rc<Connection>` between handles; it needs `Rc<RefCell<_>>` and a rework of `sized`, which holds the connection while a statement runs.
- The bundled SQLite moves with rusqlite: check the gadget SQL rules (`gadget-sql`'s allowed statements, FTS5 refusal of ADR 55) against its release notes.

A partial patch that makes the root workspace compile (982 lines, including the Cargo.toml edits; the SDK fake does not compile yet) is in the logbook: `/home/jakob/playground/2026_11_25_torchsnap-rewrite-linux/design/deps-2026-12/rusqlite-0.43-partial.patch`; the report beside it has the details.

## Findings of the 2026-12-09 dependency survey

Applied in a throwaway worktree and checked with `cargo check`. The check stopped at `torchsnap-gadget-sql`, so more errors may sit behind the nine.

- Versions: rusqlite 0.40.2 to 0.43.0 with rusqlite_migration 2.6.0 to 2.9.0 (2.9.0 is Apache-2.0). `libsqlite3-sys` links `sqlite3`, and `gadget-sql` is a path dependency of the root workspace, so both workspaces must move in one change; a version split fails to resolve.
- Scope: about 170 call sites in 34 files across both workspaces (`torchsnap-storage`, `gadgets/gadget-sql`, `gadgets/gadget-sdk`, the runtime tests). Manifests that name rusqlite today: `crates/torchsnap-storage`, `crates/torchsnap-gadget-runtime`, `gadgets/gadget-sql` and `gadgets/gadget-sdk`.
- The 9 errors are all E0596 ("cannot borrow `*conn` as mutable"): the authorizer, and with it `restrict(conn)`, needs `&mut Connection`. The change ripples into `torchsnap-storage` (`guest_sql`), the gadget SDK test host and every caller of `restrict`.
- Bundled SQLite moves to 3.54.1 (0.41: 3.54.0, minimum SQLite 3.45.3). Release notes worth reading: 0.43 rejects empty or comment-only SQL (rusqlite #1956), so a gadget that sends an empty or comment-only batch now gets an error; 0.41 adds a `Send` bound to `create_aggregate_function` and `create_window_function` and makes `Statement::column_names` and friends return iterators; 0.41 and 0.43 fix use-after-free bugs reachable from safe code (`trace_v2`, `busy_handler`, `Session::apply`); the bundled build no longer enables `SQLITE_ENABLE_MEMORY_MANAGEMENT`.
- Not tried: `gadgets/gadget-sdk` compiles the bundled C library for `wasm32-wasip2`. Build it before landing.
- New transitive crates, all MIT (checked on crates.io): `sqlite-wasm-rs` 0.5.5 to 0.6.3, `rsqlite-vfs` 0.1.1 to 0.2.0, `libsqlite3-sys` 0.38.2 to 0.40.0.
- Before landing, run the SQL tests of both workspaces and the dictionary import measurement.
- If a later rusqlite outruns rusqlite_migration again, wait for it, open a pull request upstream, or replace the crate with our own migration runner: `SqlStorage::open_with` in `crates/torchsnap-storage/src/sql_storage.rs` is its only user. The project does not stay behind on rusqlite only because of rusqlite_migration.

## Done when

rusqlite 0.43 and rusqlite_migration 2.9 in both workspaces, the confinement and the SDK fake on exclusive access, all gates and `just test-gadgets` green, licences of the landed versions checked.
