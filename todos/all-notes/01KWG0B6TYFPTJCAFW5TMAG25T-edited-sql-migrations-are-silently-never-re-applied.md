---
title: "Edited SQL migrations are silently never re-applied"
kind: bug
component: backend
---
# Edited SQL migrations are silently never re-applied

Editing an already-applied migration file changes nothing for existing databases, and no error or warning surfaces. `crates/torchsnap-storage` tracks progress only through SQLite's `user_version`, so the edited SQL never runs. This hits gadget authors hardest, whose `[storage.sql]` migrations are plain files, and it can leave existing and fresh databases with different schemas. Read in the code, not reproduced.

## Problem
The host's own stores run their migrations through `rusqlite_migration`
(`run_migrations` in `crates/torchsnap-storage/src/sql_storage.rs`), a
gadget's database runs them in `gadgets/gadget-sql/src/migrate.rs`,
which `crates/torchsnap-storage/src/guest_sql/database.rs` calls under its bounds. Both track progress solely through SQLite's `user_version` counter. It
stores no checksum of applied migration text. Consequently,
editing an already-applied migration file changes nothing for
existing databases: the migration index is unchanged, so the
edited SQL is never executed, and no error or warning surfaces.

This matters most for gadget authors: `[storage.sql]`
migrations are plain files in the gadget
(`gadgets/gadget-manifest/src/storage.rs`), and during development the natural
mistake is to edit `001_init.sql` instead of adding
`002_change.sql`. The dev database (under
`<app_data_dir>/gadget-home/<id>/sql/`) keeps the old schema
while a fresh install gets the new one, producing
works-on-fresh-install-only bugs with no diagnostic.

Fewer migrations than the database has applied are caught: such a
database does not open, and the install refuses the version
(`crates/torchsnap-install/src/decision.rs`). The gadget manual on the
docs site states the append-only rule. Only the edited migration stays
silent.

## Impact
Silent schema divergence between existing and fresh databases,
for both host-internal stores and gadget databases. Debugging
cost lands on gadget authors who have no visibility into the
mechanism.

## Suggested fix
Store a hash of each applied migration (a tiny
`_migrations(hash)` side table or a blake3 of the concatenated
prefix kept in gadget-home) and, on mismatch, fail gadget enable
with "migration N changed after being applied, add a new
migration instead".
