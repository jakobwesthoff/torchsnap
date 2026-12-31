---
title: "Retention cleanup can delete favicons that are still referenced"
kind: bug
component: backend
---
# Retention cleanup can delete favicons that are still referenced

The website-metadata retention pass can delete a favicon file that a cached metadata row is about to reference. The row then names a file that is gone until it expires, which takes up to `website_metadata.cache_ttl_days` (default 30 days). The cause is a race with a fetch in flight.

## Problem

Read in the code; not confirmed at runtime (checked 2026-11-20).

The retention job that `start_retention` registers with `RecurringWork` in `crates/torchsnap-gadget-services/src/network/website_metadata/mod.rs` runs `WebsiteMetadataService::retention_pass` every `RETENTION_INTERVAL` (30 minutes): `cache::evict_expired` returns the favicon keys of the remaining rows, and `FaviconStore::cleanup` (`favicon_store.rs`) deletes every stored file whose key is not among them.

`fetch_and_cache_inner` stores the favicon file first (`fetch_and_store_favicon`) and writes the row after (`settle`, which calls `cache::store`). A retention pass between the two steps sees an unreferenced file and deletes it, and the row written next points at a file that no longer exists. `settle_fallback` has the same order for the well-known favicon paths.

The other path this todo first described, a failed SELECT read as "no favicon is valid", is fixed: `evict_expired` returns `None` when it cannot list the keys and `retention_pass` then skips the cleanup (`36e57004`).

## Impact

An icon lost for one domain until its row expires: the row counts as a fresh cache hit, so no re-fetch is triggered. The window is short (one fetch), so this is rare and looks like random icon breakage.

## Suggested fix

Store the favicon's bytes in the metadata database, in the row that refers to them or in a table beside it, instead of a file in the `FileStorage`. Row and picture are then written and deleted in one transaction, so the race cannot happen, and the cleanup that matches files against rows goes. Favicons are at most 256 KiB (`MAX_FAVICON_BYTES`, `fetch.rs`), so a plain BLOB column is enough.

What depends on real files today (read in the code, 2026-12-30):

- `FaviconStore::resolve` returns a path, which `icon_bytes_of` in `crates/torchsnap-app/src/adapters/launcher.rs` reads.
- `disk_usage`, `cleanup` and `clear` of `favicon_store.rs` walk files.
- ADR 0010 says that binary data does not belong in SQLite. The change needs an ADR that amends it.

Clearing the cache or shortening its retention then leaves free pages in the database. The host's own databases refuse a `VACUUM` today: SQLite attaches a temporary database for it, and the confinement of ADR 0010 refuses every attach. `torchsnap_gadget_sql::vacuum::vacuum` already lifts that for one statement on a gadget's database and could serve `SqlStorage` too.

## Open questions

- Is the metadata database's one connection a bottleneck when several favicons load at once? In a bench with 3,000 pictures of 5 to 60 KiB, four threads on one connection read all of them in 69 ms, and as files in 10 ms (Linux, NVMe, warm cache, 2026-12-30). A result list shows few favicons, so this probably does not matter, but nobody measured it in the app.

## Decisions

- 2026-12-30, user: favicons move into the database, as a todo of its own and not as part of the clipboard history's move to WASM.
