---
title: "Remove dead and over-wide app APIs left from the rewrite"
kind: refactor
component: ui
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Remove dead and over-wide app APIs left from the rewrite

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings O1-7, O1-8 and O1-10, at `542da996`). Three pieces of the app's internal API have no production caller or are wider than their rule allows; each is a path a later reader takes for a live one.

## Goal

- `LauncherPort::setting` (`crates/torchsnap-app/src/ports/launcher.rs`, around 192-193) reads `settings.json` straight from the store, past `SettingsModel`; only the mock's own test calls it (`test_support/mock_launcher.rs`, around 485-486). `CoreLauncher` keeps an `Arc<dyn SettingsStore>` only for it (`adapters/launcher.rs` around 38, 51, 104-106; wiring in `adapters/core.rs` around 326). A later caller would read a value up to 150 ms stale while a drain is queued, past ADR 0090's one settings mirror.
- `registry::register_opener` (`shell/registry.rs`, around 143-160) is public; every caller outside the registry sits in a `mod tests`, and its doc says it is for "the launcher, until it becomes one", while the launcher is a `WindowSpec` now (`windows/launcher/window.rs` around 25). `registry::remove_window` (around 476-480) is public too; its only outside caller is a test (`models/settings.rs` around 611), so the guard "only the registry removes windows" (`tests/architecture.rs`, around 500-510) holds by text match only.
- `bridge::pump::pump_batched` (`bridge/pump.rs`, around 36-68) has no production caller; the console batches at the source (`ConsolePort::stream` yields batches from `Collector::next`, `adapters/console.rs` around 104-114). ADR 0090 still describes it as a crossing the app uses.

## Proposal

Delete `LauncherPort::setting`, its implementation, the `settings` field and parameter of `CoreLauncher`, the wiring argument and the mock's copy. Make `register_opener` `#[cfg(test)]` (or move it into `shell/testing.rs`) with a corrected doc; make `remove_window` private and let the settings test close through `force_close`. Delete `pump_batched` and its test, and restate ADR 0090's sentence ("batching happens at the source, as the console's collector does"). Optionally, `architecture.rs` rejects `registry::remove_window` outside `registry.rs`.

## Test

The compile and the existing tests.
