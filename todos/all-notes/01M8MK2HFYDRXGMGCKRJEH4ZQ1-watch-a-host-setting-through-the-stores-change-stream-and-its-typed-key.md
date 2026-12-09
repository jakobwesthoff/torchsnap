---
title: "Watch a host setting through the store's change stream and its typed key instead of the SettingsNotifier"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification]
---
# Watch a host setting through the store's change stream and its typed key instead of the SettingsNotifier

Found in the simplification review of 2026-11-29. A setting change reaches its watchers through two fan-outs in a row: the store's `broadcast` of `SettingChange`, read by the settings-dispatch thread, which hands every change to `SettingsNotifier`, which keeps one `watch` channel per key for six watchers. The watchers name their key as a raw string and read it through a typed `get` that panics on a value of the wrong type, although `torchsnap_base::settings::keys` already has a typed key per host setting with a default and a non-panicking `read`. A typed watch built on the store's own stream would leave one mechanism and one way to read a host key.

## Finding

- `crates/torchsnap-base/src/settings/notifier.rs` (163 lines + `notifier_tests.rs`): `SettingsNotifier` (a `Mutex<HashMap<String, watch::Sender<Value>>>`), `watch_with_initial`, `notify`, and `SettingsWatch<T>` whose `get` panics when the value does not deserialize ("This should not happen if defaults were initialized correctly").
- The relay: `crates/torchsnap-gadget-host/src/settings_dispatch.rs`, `spawn_settings_dispatch`, stage 1 calls `notifier.notify(key, value)` for every change.
- The six watchers, each with a raw key and an initial value it read itself: `torchsnap-base/src/settings/console_start.rs` (two watchers), `torchsnap-control/src/lib.rs:523` (`"control_channel.enabled"`, while `keys::ControlChannelEnabled` exists), `torchsnap-gadget-services/src/network/website_metadata/mod.rs`, `torchsnap-gadget-services/src/host_api/frecency/mod.rs` (`"frecency.enabled"`), `torchsnap-app/src/adapters/console.rs:256` and `:279`. The last one watches plain JSON on purpose, because "a typed watch panics on a value that is no level, which would end this task".
- The notifier travels as a parameter: `crates/torchsnap-app/src/adapters/core.rs` (285-402), `EarlyConsole`, `FrecencyStore::open`, `WebsiteMetadataService::new`, `start_control_server_reactor`, `console_start::start`, the headless example and `test_support/maintenance.rs`.
- The other consumer of the same stream, the app's settings adapter (`crates/torchsnap-app/src/adapters/settings.rs:66`), reads `store.subscribe()` directly.

## Why it is worth less than it costs

The second fan-out serves "a subsystem wants the latest value of one key and to wake when it changes" six times. The store's broadcast already carries every change with its value; the dispatch thread exists for the gadget host, not for these watchers. The cost: a second channel type with its own lifetime rules ("Notifier dropped, the app is shutting down"), a parameter threaded through four constructors and the app's start, raw key strings beside the typed keys, and a panic path that one caller already had to route around.

## Proposal

Add `SettingsStore::watch::<K: SettingKey>()` (or a free function over `subscribe()`), returning a watch that starts from `keys::read::<K>` of the stored value and wakes on a `SettingChange` for `K::KEY`, reading the new value with `keys::read` (a wrong type reads as the default and is logged once, as `read` already reports). On a lagged receiver it re-reads the key from the store. Move the six watchers to it with their typed keys, remove `SettingsNotifier`, `SettingsWatch`, stage 1 of the dispatch thread and the notifier parameters.

What is lost: nothing a user sees. The watchers would each hold a broadcast receiver instead of a watch receiver; six receivers on a channel that already has two.

## Effort and risk

Small to medium. Check the console, control, frecency and website metadata tests that drive the notifier directly, and the start order in `crates/torchsnap-app/src/start.rs`/`adapters/core.rs` (the early console exists before the store is fully set up; check that the store exists by then).

## To assess

- Does the early console need a watch before the settings store exists? If so, that one case needs a small bridge, or the console waits for the store.
- `blocking_changed` has one user, the website metadata TTL thread (`torchsnap-gadget-services/src/network/website_metadata/mod.rs`); the new watch needs a blocking form for it, or that thread becomes a task.

Found by Opus in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small to medium.
- Holds; there are seven `watch_with_initial` sites (the todo says six, lists seven). The website metadata cache TTL setting stays (Jakob, asqr round 96, 2026-11-30), so its watcher thread remains the only `blocking_changed` user and the new watch still needs a blocking form.
