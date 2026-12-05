---
title: "SettingsModel swallows a foreign change after a missed echo"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, concurrency, config]
---
# SettingsModel swallows a foreign change after a missed echo

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (findings S2-8 and O3-6, at `542da996`). `SettingsModel` recognises the echoes of its own writes with a per-key counter. Two paths leave a counter raised for good; from then on the next real change of that key by someone else is taken for an echo and dropped, so the mirror and every page keep a stale value until restart.

## Problem

`crates/torchsnap-app/src/models/settings.rs`: `take_queue` (around lines 213-224) raises `pending[key]` for each drained key; `apply_change` (around 269-285) lowers it when an announcement arrives and ignores the announcement while the counter is above zero, without comparing values.

- (a) `Broadcast::Lagged` calls `reload()` (around 286-310), which rebuilds the entries but never touches `pending`. An echo lost in the lag is never counted down.
- (b) `drain_finished` with `Err(BridgeError::TaskFailed)` (the pool job panicked or was cancelled, so `port.write` never ran its notify loop) leaves `pending` raised too.

Read in the code (2026-11-17). Path (a) needs the store's broadcast channel to overflow while the main thread is busy (a burst of writes, for example a slider drag or a gadget writing many settings); the trigger is a hypothesis, the code path is not.

## Impact

After one such event a later write by core to that key (the updater's `updates.*` keys once they notify, a control-API change, an install enabling a gadget) never reaches the mirror. Settings shows the old value, and the next drain of a user edit can write the stale mirror value back over the newer one. It does not heal itself.

## Suggested fix

Robust: store the value written next to the counter and treat an announcement as an echo only when its value equals what was written. Minimal: `reload()` clears `pending` for every key not carried by the running drain, and `drain_finished` lowers `pending` for the batch's keys on `Err`.

## Test

Model test with a fake port: write key k (drain runs, echo not delivered), deliver `Broadcast::Lagged(1)`, then a foreign change of k to 2; the mirror reads 2 and `SettingChanged` was emitted. A second test makes the pool job fail and asserts the same.
