---
title: "CachedComponent re-acquire trusts a cache file that can vanish or go stale"
kind: bug
component: gadget-host
---
# CachedComponent re-acquire trusts a cache file that can vanish or go stale

Re-acquiring a `CachedComponent` after release assumes its cache file still exists and still matches the source. If the file is removed, every later acquire fails and the gadget stays wedged until app restart, although it could be recompiled. For a dev `DirectorySource` gadget, a rebuilt `.wasm` is silently ignored after a release and re-acquire cycle.

## Problem
Read in the code, not reproduced; still so on R3's branch `rw-r3async` (2026-11-20). After the first acquire, `acquire_inner` takes the fast path for all later acquires (the `Some(resolved)` arm in `crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`):

```rust
Some(resolved) => {
    // Re-acquire after release: cache file is
    // guaranteed to exist from the first acquire.
    let c = self.runtime.deserialize_component(&resolved.cache_path)
        .context("re-acquire component from cache")?;
```

The "guaranteed to exist" assumption fails in two ways.

The file can be gone. Anything that clears `<gadget-home>/<id>/compile-cache/` between `release()` and re-acquire makes every future acquire fail with a deserialize error. Possible causes include user cleanup, a second `CachedComponent` for the same gadget pruning to a different filename, or disk restoration. There is no fallback to the `first_acquire` compile path, so the gadget is wedged until app restart even though all inputs to recompile it are still available.

Dev sources go stale. `resolved.cache_path` pins the blake3 hash of the WASM bytes read at first acquire. For a `DirectorySource` dev gadget, rebuilding the `.wasm` and then triggering a release and re-acquire cycle (for example when the gadget is disabled and enabled again) silently reloads the old compiled component. The developer's new build is ignored until the `CachedComponent` itself is reconstructed.

A minor related note: the engine-compat half of the cache filename comes from `std::collections::hash_map::DefaultHasher` (the engine-compat hash in `crates/torchsnap-gadget-runtime/src/runtime/engine.rs`). Its output is not guaranteed stable across Rust releases. The failure direction is safe (a spurious recompile after a toolchain bump), so this is only worth fixing opportunistically alongside the above.

## Impact
The first case turns a recoverable cache miss into a persistent gadget load failure. The second produces confusing stale-code behavior in exactly the workflow (dev iteration) that the directory source exists for.

## Suggested fix
On a re-acquire deserialize failure, fall back to the `first_acquire` path instead of propagating the error. For dev (`DirectorySource`) gadgets, skip the `resolved` fast path, or re-hash the wasm bytes when the file mtime changed. Tests in `cached_component.rs`: delete the cache file between release and re-acquire and expect a recompile; rewrite a directory source's `.wasm` between release and re-acquire and expect the new component.

## Also found by Fable

Added in the simplification review of 2026-11-29. The stale-file risk of this todo exists because of a shortcut that saves very little: after a `release()` the next acquire skips reading the WASM bytes and hashing them, and deserializes the remembered cache path directly (`ResolvedCache`, `Outcome::ReAcquire`, `acquire_inner` in `crates/torchsnap-gadget-runtime/src/runtime/cached_component.rs`, around lines 67-75 and 220-236 on 2026-12-05). A release happens when a gadget is turned off or crashes (`bridge.rs`, `release_component`), so the shortcut is taken when a user turns a gadget on again, at most a few times per session. What it saves is one read of the component file and one blake3 hash over a few megabytes.

Proposal: delete `ResolvedCache` and the `ReAcquire` outcome. Every acquire of a component that is not in memory takes the first-acquire path: read, hash, look for the cache file, compile on a miss. A cache file that vanished or went stale is then a cache miss like any other, and this todo's bug is gone without a check of its own. The `acquire()` entry point that only tests call can go with it (it is on the dead-code list of `01M8MJT4T2TVB1QS3KVK4AC97Q-remove-the-code-that-only-allow-dead-code-keeps-alive.md`).

What would be lost: a few milliseconds when a gadget is turned on again.
