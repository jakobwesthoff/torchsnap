---
title: "Upgrade rusqlite past 0.40 together with rusqlite_migration"
kind: chore
component: backend
origin: upstream
tags: [dependencies]
---
# Upgrade rusqlite past 0.40 together with rusqlite_migration

The 0.16.0 dependency round on 2026-11-06 left `rusqlite` on 0.40.2 because `rusqlite_migration` 2.6.0 required `rusqlite ^0.40`. The two cannot use different `rusqlite` versions in one build: both pull `libsqlite3-sys`, which links the native library, so cargo allows only one. That block has partly lifted.

## State on crates.io (checked 2026-12-05)

- `rusqlite` has 0.41.1 (2026-10-28), 0.42.0 (2026-11-11) and 0.43.0 (2026-11-15), all MIT.
- `rusqlite_migration` 2.7.0 (2026-11-10) requires `rusqlite ^0.41.0`, 2.8.0 (2026-11-23) requires `^0.42.0`, and 2.9.0 (2026-11-23, Apache-2.0) requires `^0.43.0`.

So the block has lifted completely: `rusqlite` 0.43.0 with `rusqlite_migration` 2.9.0 can land now. The workspace still has `rusqlite` 0.40.2, `rusqlite_migration` 2.6.0 and `libsqlite3-sys` 0.38.2 in `Cargo.lock` (2026-12-05), even after the dependency round of that day.

## Scope

- `crates/torchsnap-storage/Cargo.toml` (`rusqlite` and `rusqlite_migration`) and `crates/torchsnap-gadget-runtime/Cargo.toml` (`rusqlite`): `rusqlite` to 0.43 and `rusqlite_migration` to 2.9. Read both licences, and those of what they pull in, from `cargo metadata` for the exact versions that land (project rule).
- `gadgets/gadget-sdk/Cargo.toml` pins `rusqlite = "0.40"` for the `testing` feature's in-memory database. The gadgets workspace has its own `Cargo.lock`, so it can move separately, but keeping one SQLite version across both workspaces avoids two behaviours in tests.
- If a later `rusqlite` outruns `rusqlite_migration` again: wait for it, open a pull request upstream, or replace the crate with the project's own migration runner (`SqlStorage::open_with` in `crates/torchsnap-storage/src/sql_storage.rs` is its only user). The project must not stay behind on `rusqlite` only because of the extra work.

## Done when

- `rusqlite` is on its newest release (0.43 on 2026-12-05) with `rusqlite_migration` 2.9, in the root workspace and in `gadgets/gadget-sdk`, and `just fullcycle` passes.
