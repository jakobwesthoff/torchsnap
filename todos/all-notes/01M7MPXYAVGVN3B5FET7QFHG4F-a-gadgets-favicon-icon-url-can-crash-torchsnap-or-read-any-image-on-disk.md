---
title: "A gadget's favicon icon URL can crash Torchsnap or read any image on disk"
kind: bug
component: backend
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, security, capabilities]
---
# A gadget's favicon icon URL can crash Torchsnap or read any image on disk

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings O4-1 and O4-2, at `542da996`). Any WASM gadget, with no permission, can return a search entry whose icon is a `torchsnap-favicon://localhost/<key>.<ext>` URL. The key is never validated. A short key makes the host panic in a GPUI background task, which aborts the process; a key with `..` or a leading `/` makes the host read and draw any image file on the user's disk.

## Problem

- `crates/torchsnap-core/src/wasm/bindings.rs`, `classify_gadget_asset_path` (around lines 327-330 and 363): every string that starts with the host favicon scheme passes through unchanged ("the host owns the scheme … no gadget-issued payload to validate").
- `crates/torchsnap-app/src/adapters/launcher.rs`, `resolve_favicon` (around 139-143), splits `localhost/<rest>` at the last `.` and calls `FaviconStore::resolve(key, ext)` (`crates/torchsnap-core/src/network/website_metadata/favicon_store.rs`, around 95-103), which calls `StorageKey::from_raw(key)` with no check (its doc leaves validation to the caller; `storage/file_storage.rs` around line 49) and then `FileStorage::resolve`, which does `&hex[..2]` (around 110-113).
- Crash (O4-1): a key shorter than 2 bytes, or one whose second byte falls inside a multi-byte character (`"aé"`), panics. `icon_bytes` runs in `cx.background_spawn` (`windows/launcher/mod.rs`, around 853-859). GPUI's mac dispatcher runs those tasks through `extern "C" fn trampoline` (Zed `faf8f0b6`, `crates/gpui_apple/src/dispatcher.rs`, around 192-200) without `catch_unwind` or async-task's `propagate_panic`, so the panic unwinds out of an `extern "C"` function and the process aborts. In the Tauri build the same panic killed only the protocol handler's own thread.
- Traversal (O4-2): `torchsnap-favicon://localhost/../../../../../Users/<u>/Desktop/shot.png` gives key `../../../../../Users/<u>/Desktop/shot`, and `base_dir.join("..").join("<key>.png")` walks out of the favicon cache. A key starting with `/` makes `join` replace the base with an absolute path. `path.exists()`, `read_limited`, `checked_icon` and the image is drawn. This bypasses the rule in `bindings.rs` (around 226-231) that drops absolute and foreign icon paths. The Tauri build did not have it: WKWebView normalised dot segments before the protocol handler (`main:src-tauri/src/network/website_metadata/protocol.rs`, around 153-160). `read_limited` also does a blocking `File::open`, so a key naming a FIFO hangs a GPUI background worker.

Read in the code (2026-11-17), not reproduced.

## Impact

A malicious or buggy user gadget that emits such an icon for a common query kills the app every time the launcher shows that row, again after every relaunch. Or it shows the user's screenshots and photos in its rows, a capability gadgets are denied, visible on a shared or recorded screen.

## Suggested fix

Validate in one place before any path is built: `StorageKey::parse` (or a checked `from_raw`) accepts exactly 64 lowercase hex characters; `FaviconStore::resolve` accepts only an extension from the set the store writes, `{webp, svg, png, ico, jpg, gif, bin}` (`try_store_as_webp` and `ext_from_content_type`, `favicon_store.rs` around 199-208), and returns None otherwise; `bindings.rs` checks the host-favicon class against that shape and drops a non-matching icon with a warning. As depth: `FileStorage::resolve` refuses a non-hex key, and the app's `resolve_favicon` checks that the resolved path starts with the store's base directory. Plain absolute icon paths cannot reach `read_limited` from WASM gadgets (dropped by `classify_gadget_asset_path`), and built-in gadgets pass host-made cache paths, so the FIFO case closes with this fix.

## Test

Core: `FaviconStore::resolve` with keys `"a"`, `"aé"`, `"../x"`, `"/etc/x"` returns None and does not panic. App: `icon_bytes_of` with `AssetIcon("torchsnap-favicon://localhost/a.png")` returns None; with a key `../../<tempdir>/real.png` pointing at a real PNG it returns None.
