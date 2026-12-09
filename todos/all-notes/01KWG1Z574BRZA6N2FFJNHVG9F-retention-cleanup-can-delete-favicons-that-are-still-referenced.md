---
title: "Retention cleanup can delete favicons that are still referenced"
kind: bug
component: backend
---
# Retention cleanup can delete favicons that are still referenced

The website-metadata retention pass can delete a favicon file that a cached metadata row is about to reference. The row then names a file that is gone until it expires, which takes up to `website_metadata.cache_ttl_days` (default 30 days). The cause is a race with a fetch in flight.

## Problem

Read in the code; not confirmed at runtime (checked 2026-11-20 against R3's branch `rw-r3async`).

The retention job that `start_retention` registers with `RecurringWork` in `crates/torchsnap-gadget-services/src/network/website_metadata/mod.rs` runs `WebsiteMetadataService::retention_pass` every `RETENTION_INTERVAL` (30 minutes): `cache::evict_expired` returns the favicon keys of the remaining rows, and `FaviconStore::cleanup` (`favicon_store.rs`) deletes every stored file whose key is not among them.

`fetch_and_cache_inner` stores the favicon file first (`fetch_and_store_favicon`) and writes the row after (`settle`, which calls `cache::store`). A retention pass between the two steps sees an unreferenced file and deletes it, and the row written next points at a file that no longer exists. `settle_fallback` has the same order for the well-known favicon paths.

The other path this todo first described, a failed SELECT read as "no favicon is valid", is fixed: `evict_expired` returns `None` when it cannot list the keys and `retention_pass` then skips the cleanup (`36e57004`).

## Impact

An icon lost for one domain until its row expires: the row counts as a fresh cache hit, so no re-fetch is triggered. The window is short (one fetch), so this is rare and looks like random icon breakage.

## Suggested fix

Either give new files a grace period (`cleanup` skips files younger than a few minutes; `FileStorage::entries` already returns each file's metadata), or keep a short-lived set of keys stored by fetches in flight that the retention pass respects. A test can pin the order with a hook between the file store and the row write.
