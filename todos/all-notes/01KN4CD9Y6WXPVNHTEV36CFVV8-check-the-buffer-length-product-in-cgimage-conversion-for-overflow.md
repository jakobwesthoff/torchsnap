---
title: "Check the buffer length product in cgimage_conversion for overflow"
kind: bug
component: platform
origin: review
tags: [security, macos]
---
# Check the buffer length product in cgimage_conversion for overflow

Found in the unsafe and fragile patterns audit: a codebase audit for remaining unsafe blocks, fragile pointer patterns, and unrecoverable panics in production code paths. This is one of three items that audit flagged; the other two are filed as separate todos. The code is `cgimage_to_dynamic_image` in `crates/torchsnap-core/src/platform/macos/cgimage_conversion.rs` (the product around line 88, the slice around line 91, read 2026-11-20). It renders the app icons that WASM gadgets with the `icon-cache` capability ask for by bundle identifier: `AppIconResolver` in `crates/torchsnap-core/src/icons/app_icon.rs` calls `icon_image_for_path` in `platform/macos/app_resolver.rs`.

## Problem

`slice::from_raw_parts` uses `height * bytes_per_row` to compute
the buffer length, and `bytes_per_row` is itself `width * 4`. For
extremely large images either `usize` product can overflow, producing a
wildly incorrect slice length and UB. Read in the code, not reproduced:
`CGBitmapContextCreate` probably refuses a context whose `bytes_per_row`
is smaller than the width needs, so the overflow may be unreachable in
practice; the checked product makes that independent of Core Graphics.

```rust
let premultiplied = unsafe {
    std::slice::from_raw_parts(data_ptr as *const u8, total_bytes)
};
```

## Suggested fix

Replace both multiplications with `checked_mul`
(`width.checked_mul(4)` and `height.checked_mul(bytes_per_row)`, each
with `.context("image too large")?`) before the context is created.
A unit test can call the arithmetic as a small helper with `usize::MAX`
dimensions, since a real `CGImage` of that size cannot be made.

## Not flagged by the audit (acceptable)

- **The other `unsafe` blocks of `cgimage_conversion.rs`**: Unavoidable
  Core Graphics FFI, well-commented safety blocks.
- **Detached `thread::spawn`** (clipboard, gadget_host): All have
  proper shutdown coordination via condvars/channels. The paste
  thread (`crates/torchsnap-core/src/gadgets/clipboard/mod.rs`, around
  line 530) is fire-and-forget by design.
  (The native calculator's retention thread was deleted in the
  WASM port and replaced by the host scheduler, see ADR 0032.)
- **`.unwrap()` in test code**: Standard test practice in the
  remaining native gadgets, not a production concern.

The audit also accepted a `*mut c_void` to `&NSWindow` cast in the Tauri
app's `lib.rs`; it went with Tauri.
