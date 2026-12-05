---
title: "FileStorage::store writes non-atomically"
kind: bug
component: backend
---
# FileStorage::store writes non-atomically

`FileStorage::store` in `crates/torchsnap-core/src/storage/file_storage.rs` writes blobs directly to their final path. A crash or power loss mid-write leaves a truncated file there, and later `load` calls return the corrupt bytes as valid, because the key hashes the lookup input and not the content. One consumer keeps user data that cannot be fetched again: the clipboard history. Read in the code, not reproduced (checked 2026-11-20).

## Problem

`FileStorage::store` creates the shard directory and writes the blob with a direct `fs::write` to the path `resolve` returns. A crash or power loss mid-write leaves a truncated file at the final path, and every later `load` returns the corrupt bytes. The key is a hash of the lookup input (a domain, an entry id), not of the content, so the corruption cannot be detected.

Contrast `CachedComponent::first_acquire` (`crates/torchsnap-core/src/wasm/runtime/cached_component.rs`), which writes to a `cwasm.tmp` sibling and renames it into place, the established pattern in this codebase for crash-safe writes.

## Impact

`FileStorage` has three consumers:

- the favicon store of the website metadata service (`crates/torchsnap-core/src/network/website_metadata/favicon_store.rs`) and the icon cache (`crates/torchsnap-core/src/icons/icon_cache.rs`): a corrupt icon until the entry is evicted or refreshed;
- the clipboard history (`crates/torchsnap-core/src/gadgets/clipboard/storage.rs`), which stores large and binary clipboard content, images among them, as files: a truncated file is a history entry lost for good, since the content cannot be fetched again.

## Suggested fix

Write to `<path>.tmp` and `fs::rename` it into place, mirroring the compile cache. A test that leaves a `.tmp` file behind (a write that fails before the rename) and checks that `load` does not return it pins the behaviour; `entries()`, which the cleanup passes walk, should skip leftover `.tmp` files or remove them.
