---
title: "Use spawn_blocking instead of std::thread::spawn for Tokio-dependent threads"
kind: improvement
component: backend
origin: implementation
tags: [concurrency]
---
# Use spawn_blocking instead of std::thread::spawn for Tokio-dependent threads

A background thread started with `std::thread::spawn` that calls `blocking_changed()` or other code relying on a Tokio runtime works only while a runtime handle is reachable from that thread. Any code in such a thread that touches reqwest or other Tokio I/O can panic with "no reactor running". The pattern was found while implementing `WebsiteMetadataService`, where background favicon fetches on `std::thread::spawn` panicked for that reason and were fixed by switching to `spawn_blocking`.

As of 2026-11-17 no production background thread blocks on Tokio-dependent code. This todo stays as a rule to apply when such a thread appears.

## Affected code

- `crates/torchsnap-core/src/network/` has no `std::thread::spawn` any more. The retention thread of `website_metadata` and the Tauri gadget asset protocol handler are gone.
- The two remaining `std::thread::spawn` sites are test helpers: `crates/torchsnap-core/src/console/collector.rs` line 1337 (inside `mod tests`, which starts at line 814) and `crates/torchsnap-core/src/gadget_host.rs` line 2792 (inside `pub(super) mod tests`, lines 1634 to 3199). Neither is production code.
- The WASM scheduler in `crates/torchsnap-core/src/wasm/bridge.rs` (`scheduler_loop`) calls the guest export inline on a tokio task. See ADR 0032 and the comment block in `scheduler_loop` that explains when a future pathological task could justify wrapping in `spawn_blocking`.

## Recommended fix

Spawn a thread that calls `blocking_changed` or other Tokio I/O with `spawn_blocking` on the Tokio runtime instead of `std::thread::spawn`. Threads that are purely synchronous (for example `Condvar::wait_timeout` loops with no async calls) can stay on `std::thread::spawn`.
