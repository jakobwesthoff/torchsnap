---
title: "Fix how long website metadata is cached instead of a user setting with its own watcher thread"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, config]
---
# Fix how long website metadata is cached instead of a user setting with its own watcher thread

Found in the simplification review of 2026-11-29. Settings offers `websiteMetadata.cacheTtlDays`, 1 to 90 days (default 30), for how long a fetched website title or favicon is kept. To follow the setting live, the website metadata service spawns a detached thread that blocks on a settings watch and writes an `AtomicU32` that every lookup and the retention sweep read. A cache lifetime is not a decision a user can make better than the host; the page's "Clear" action already covers the case "I want fresh titles now".

## Finding

- `crates/torchsnap-settings/src/keys.rs:75-79`, `WebsiteMetadataCacheTtlDays`, and its `ensure` at 273.
- `crates/torchsnap-network/src/website_metadata/mod.rs`: `new` takes `notifier` and `initial_ttl_days` (263-268), builds `cache_ttl_days: Arc<AtomicU32>` (282) and the unjoined `std::thread::spawn` loop over `ttl_watch.blocking_changed()` (285-293); readers at 354 (retention) and 409 (lookup).
- `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`: the default (174) and the page item; `crates/torchsnap-app/src/adapters/core.rs` reads the initial value and passes it (around 348).
- Tests: `host_pages_tests.rs` (87, 376-416), `models/settings_tests.rs` (511-523), `adapters/core_tests.rs:26`, `keys_tests.rs:182`; the headless example (`crates/torchsnap-core/examples/headless.rs:335`).
- Docs: `docs/Gadget-Architecture/06-settings-reactivity.md:47`, and the user docs in torchsnap-docs if they list the setting.

## Why it is worth less than it costs

The case: a user who wants titles and favicons refetched more or less often than monthly. The cost: a setting with a range and a page item, the only `blocking_changed` user of the settings watch (which keeps that API alive), a thread per service that never ends, an atomic read on every lookup, and tests on four levels for a value nobody is likely to touch.

## Proposal

A constant `CACHE_TTL: Duration` (30 days) in the service. Remove the key, its default and page item, the watcher thread and the atomic, and the `notifier`/`initial_ttl_days` parameters of `WebsiteMetadataService::new`. Keep the Clear action and the stats. A stored `websiteMetadata.cacheTtlDays` in an existing `settings.json` is ignored (check whether the store keeps unknown keys or drops them on save).

What is lost: a user who set 7 or 90 days goes back to 30.

## Effort and risk

Small. Check the Settings page screenshots (one item fewer on that page), the website metadata service tests that set a short TTL (they can pass a TTL through a test-only constructor), and the docs above. If the SettingsNotifier todo goes ahead, this removes its only `blocking_changed` caller.

## To assess

- Does Jakob want this knob in Settings? It came over from the Tauri app's page.
- Same question for other host knobs while at it: `launcher.escape` (three modes) and `launcher.confirmDestructive` are real UX choices and stay; this one is a cache detail.

## Lead's pre-assessment (2026-11-30)

- Verdict: decide (small either way). Holds; `blocking_changed` has one caller.
- Question for Jakob: drop the "website metadata cache days" setting for a fixed 30 days (the Clear action stays), or keep it? I lean to dropping. Ask together with 01M8MM648T. Relates to the existing todo `01KWG41QFCPJVHAXT8R11X2ZR1` about the retention slider, which closes or shrinks with it.

## Relations

- Relates to: [Watch a host setting through the store's change stream and its typed key instead of the SettingsNotifier](01M8MK2HFYDRXGMGCKRJEH4ZQ1-watch-a-host-setting-through-the-stores-change-stream-and-its-typed-key.md), this setting is the only blocking watcher

Found by Opus in the review of 2026-11-29 (simplification).
