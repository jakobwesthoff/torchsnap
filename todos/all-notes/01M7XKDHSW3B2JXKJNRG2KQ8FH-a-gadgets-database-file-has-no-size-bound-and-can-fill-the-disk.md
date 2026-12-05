---
title: "A gadget's database file has no size bound and can fill the disk"
kind: bug
component: gadget-host
status: needs-discussion
origin: implementation
tags: [gpui-rewrite, security]
---
# A gadget's database file has no size bound and can fill the disk

Found while planning the SQL time and memory bounds for gadgets (2026-11-20). Those bounds limit how long a gadget's statement runs and how much memory its connection holds, but not how large its database file grows. A gadget with `sql-storage` can insert rows until the disk is full, which hurts every program on the machine, not only Torchsnap.

## Problem

Read in the code (2026-11-20). The host opens a gadget's database at `<gadget home>/sql/storage.sqlite3` (`crates/torchsnap-core/src/gadget_host.rs`, where it builds the `SqlStorageCap`) and configures it in `configure_connection` (`crates/torchsnap-core/src/storage/sql_storage.rs`): WAL, a 5 s busy timeout, `synchronous = normal`, foreign keys, a 2 MB page cache. Nothing sets `PRAGMA max_page_count`. The time cost of `count(*)`, `DROP TABLE`, FTS3's `optimize()` and the FTS commands `'optimize'`, `'rebuild'` and `'integrity-check'` (an insert into the index table, which the authorizer cannot tell apart) also grows with the file, which ADR 0118 states as a consequence; this size bound is what bounds them.

## Suggested fix

The host sets `PRAGMA max_page_count` on each gadget connection, so a write past the bound fails with SQLite's "database or disk is full" and the database stays usable. The pragma allowlist of a gadget connection (`crates/torchsnap-core/src/storage/guest_sql/policy.rs`) denies every pragma not listed, `max_page_count` among them, so a gadget cannot raise the limit again. ADR 0118 gains the bound.

Tests: an insert loop on a gadget database stops at the bound with the "full" error and the database still answers a read; a gadget's `PRAGMA max_page_count = <larger>` fails with "not authorized"; a host store has no such bound.

## Open questions

- The size of the bound, and whether a gadget's manifest may ask for more.
- SQLite's documentation says the limit cannot go below the database's current size. Check what that means for a gadget whose database is already larger.
- Whether the WAL file (`storage.sqlite3-wal`) and temporary files of large sorts need a bound of their own, since `max_page_count` counts only the database's pages.
