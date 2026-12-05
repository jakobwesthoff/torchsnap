---
title: "Switching a gadget off during its startup enable runs disable at the same time"
kind: bug
component: gadget-host
origin: review
tags: [concurrency, gpui-rewrite, rewrite-review]
---
# Switching a gadget off during its startup enable runs disable at the same time

At startup, `initialize_and_start` in `crates/torchsnap-core/src/gadget_host.rs` (Phase 2) calls each gadget's `enable()` directly, outside the slot's settings dispatcher. A switch-off arriving while a slow startup `enable()` runs goes through the dispatcher and runs `disable()` concurrently with it. Exit disable bypasses the dispatcher the same way. Found on 2026-10-21 in the review of the settings dispatcher fix, read in the code, not reproduced.

## Impact

Rare: a gadget can end up half-enabled or with resources from `enable()` that `disable()` already released.

## Suggested fix

Route the startup enable through the slot as well, with a start kind that distinguishes startup from a user switch-on, so enable and disable for one gadget are always serialized.

## Quit races an enable in flight (review 2026-11-17)

Found again in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-13, at `542da996`), for the exit path, with a sharper consequence. ADR 0090 promises that quit blocks the main thread until every gadget is disabled, but `GadgetHost::disable_all` (`crates/torchsnap-core/src/gadget_host.rs`, around lines 1318-1322) calls `slot.gadget.disable()` directly on the main thread, outside the slot's `CoalescingDispatcher`. It neither waits for a running dispatch nor stops new ones, and leaves `slot.enabled` unchanged.

Sequence: `app_state::shutdown` (`crates/torchsnap-app/src/app_state.rs`, around 100-110) first runs `settings.flush_blocking()`, which writes and announces any queued `enabled.<id>`; the announcement is applied on the `settings-dispatch` std thread (`settings/dispatch.rs`, around 36-63) through the slot to `gadget.enable()`. Then `CoreShutdown::run` calls `disable_all`. `WasmGadgetBridge::disable` is a no-op when no instance is stored yet (`wasm/bridge.rs`, around 615-620); `enable` stores the instance in `ensure_instance` and then runs the guest's enable and `spawn_scheduler` (around 591-612). Interleavings: (1) disable runs before the instance is stored, does nothing, enable completes, the process exits with the gadget enabled and its guest `disable()` never called; (2) disable takes the instance while enable is between `ensure_instance` and `spawn_scheduler`: the guest gets `disable()` before or during its `enable()`, and a scheduler starts on a disabled instance.

The window is a gadget's whole enable, which for a WASM gadget includes compiling or loading the component (seconds on a cold cache). Scenario: the user switches a gadget on in Settings and quits from the tray while it starts, or presses Cmd+Q within the settings quiet period, whose flush queues the enable. A gadget that persists state in `disable()` loses it, which the synchronous quit was designed to prevent. Impact raised from low to normal for this reason.

Fix for the exit path: a `shutting_down` flag on `GadgetHost` that `slot.submit` checks (new changes are dropped); `disable_all` goes through each slot's dispatcher (enqueue `Enabled(false)` and drain on the calling thread) or takes a per-slot lifecycle mutex that enable and disable both hold, so it waits for an enable in flight; it also sets `slot.enabled` to false.

Test: a fake gadget whose `enable()` blocks on a barrier; submit `Enabled(true)` on a thread, call `disable_all` while enable blocks, release the barrier; the recorded calls end with `disable()` after `enable()`, and no enable runs after `disable_all` returned. Fails today.
