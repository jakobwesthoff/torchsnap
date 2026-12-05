---
title: "The shortcut reactor blocks a tokio worker on the main thread"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency]
---
# The shortcut reactor blocks a tokio worker on the main thread

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-4, at `542da996`). Core's shortcut reactor calls `HostServices::register_shortcuts` synchronously inside an async task on a tokio worker, and the GPUI adapter answers it with `MainThread::ask`, a blocking wait of up to 2 s. A tokio worker is parked for as long as the main thread is busy, and on a timeout every shortcut is reported refused although the old registrations still work.

## Problem

`crates/torchsnap-core/src/gadget_host.rs` (around lines 770-781): `crate::runtime::spawn(async move { while rx.recv().await.is_some() { … host.register_all_shortcuts(&services); } })`; `register_all_shortcuts` calls `services.register_shortcuts` (around 870). `GpuiHostServices::register_shortcuts` off the main thread does `self.main_thread.ask(…)` (`crates/torchsnap-app/src/adapters/host_services.rs`, around 236-253), which blocks in `recv_timeout` (`bridge/main_thread.rs`, around 188). Every other blocking crossing goes through `spawn_blocking` (`control/mod.rs` around 381, hotkey presses `host_services.rs` around 48, `bridge::call`). ADR 0090 says `ask` waits up to 2 s but not where it may be called from. On timeout the adapter maps every key to the error ("the app did not answer in time"), so Settings shows all shortcuts as refused. Read in the code (2026-11-17).

## Impact

The core runtime has one worker per core, shared by search, the control server's accept loop, settings dispatch and favicon fetches. A shortcut change while the main thread is busy (a long frame, a modal, a launcher with a slow first frame) stalls one worker up to 2 s; latency spikes rather than a deadlock, since the changes coalesce.

## Suggested fix

Run `register_all_shortcuts` through `crate::runtime::spawn_blocking` in the reactor. Document in ADR 0090 and `main_thread.rs` that `ask` is for the blocking pool or plain threads only, never an async task, with a debug assertion (`tokio::task::try_id().is_none()`). On Timeout keep the previous problems instead of marking all rejected.

## Test

Core: a `HostServices` fake whose `register_shortcuts` sleeps 500 ms on a current-thread runtime; a second spawned async task still makes progress during the registration (starves today). App: `ask` from inside a tokio task trips the debug assertion.
