---
title: "Trapped gadget stays enabled but can never be called again"
kind: bug
component: gadget-host
origin: implementation
tags: [error-handling, gpui-rewrite, rewrite-review]
---
# Trapped gadget stays enabled but can never be called again

A gadget whose guest call fails stays enabled with a dead component. That covers a panic in the gadget, which `panic = "abort"` in `gadgets/Cargo.toml` turns into a trap, and any other error out of the call. Every later call then fails, and only disabling and re-enabling the gadget or restarting Torchsnap recovers it. This was found while researching native keep-awake (`docs/research/native-keep-awake.md`, section 7.1), where it would leave a wake lock held with no way to end it from the launcher.

## Problem

wasmtime 49.0.0 (`Cargo.lock`) poisons the store on any failed
component call:

- `src/runtime/component/func.rs:389-391`: `if result.is_err() {
  store.0.set_trapped(); }`
- `func.rs:468-469`: every later call bails with
  `Trap::CannotEnterComponent` once `!store.0.may_enter()`
- `src/runtime/component/store.rs:292-298`: `may_enter` is false "only
  [if] self has been poisoned due to a trap"

The bridge treats every guest-call error as a one-off and keeps the
instance:

- `search()` logs `search() failed` and returns `None`
  (`Gadget::search` in `crates/torchsnap-core/src/wasm/bridge.rs`). The gadget silently drops out
  of the results and logs an error on every keystroke.
- `entries()` logs and returns an empty list (`Gadget::entries` in `bridge.rs`).
- `execute()` and `handle_message()` return the error to the caller
  (`Gadget::execute` and `Gadget::handle_message` in `bridge.rs`).
- `setting_changed()` logs (`Gadget::setting_changed` in `bridge.rs`).
- Scheduled tasks log `scheduled task ... failed` on every fire, and the
  scheduler keeps running (the task scheduler in `bridge.rs`).

Only a failed `enable()` tears the instance down (`Gadget::enable` in
`bridge.rs`, ADR 0033), and `GadgetHost` then clears the slot's runtime
flag and keeps the error for Settings (`enable_gadget` in
`crates/torchsnap-core/src/gadget_host.rs`, `EnableFailures` in
`crates/torchsnap-core/src/gadget_status.rs`, ADR 0063). Only the `enable()`
call recognises a trap (`guest_trapped` in
`crates/torchsnap-core/src/wasm/runtime/instance.rs`, which words the error). Nothing
looks for the trapped state after any other call (`may_enter` is not
used anywhere in `crates/torchsnap-core/src`).

`disable()` still works on a trapped instance. The guest `disable()`
call fails and is logged, but `clear_caps()` runs and the store is
dropped (`Gadget::disable` in `bridge.rs`). A later `enable()` builds a fresh
instance.

## Impact

- The gadget disappears from search without any visible error. The log
  fills with one error per keystroke and per scheduled fire.
- Resources the host holds for the gadget stay held until disable or
  quit. These include SQL handles in the store's `ResourceTable`, and any
  future host-owned resource such as the wake lock proposed in
  `docs/research/native-keep-awake.md`. For an infinite keep-awake
  session, that would keep the Mac awake with no launcher entry to end it.
- Third-party gadgets are user-installable (ADR 0035), so a buggy gadget
  is an expected case, not an edge case.

## Suggested fix

Detect the poisoned state in the bridge and tear the instance down the
way a failed `enable()` does. Stop the scheduler, run `clear_caps()`,
drop the store, and clear the slot's `enabled` flag in `GadgetHost`.
Detection can use the error (downcast to `wasmtime::Trap`) or ask the
store whether it is still enterable before and after each call. Log the
trap once, with the gadget id and the call that failed.

## Open questions

- Quarantine until the user re-enables the gadget, or restart it
  automatically with a backoff and a retry limit?
- Is the in-memory `enabled` flag alone enough, or should the settings
  UI show the gadget as crashed? A failed `enable()` is now shown in
  Settings with its error and a Retry button (ADR 0063, ADR 0064), so a
  trapped gadget could reuse that mechanism.
- Should an error returned by a host import, which also poisons the
  store, be treated like a guest panic?

## Tests

A fixture gadget under `crates/torchsnap-core/tests/fixtures/` panics on
demand in `search`, `execute`, `handle-message`, `run-task` and
`on-setting-changed`. The test asserts that after the first failure the
instance is gone, no further calls reach it, its resources are released,
and re-enabling gives a working instance.

## Update (2026-11-06)

Torchsnap is on wasmtime 49.0.5. The behaviour still holds there, but the line numbers above have moved: `set_trapped` and the `may_enter` check in `component/func.rs`, `may_enter` in `component/store.rs`.

## Prerequisite: keep the trap type in the error (review 2026-11-17)

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O3-7, at `542da996`). The suggested detection above ("downcast to `wasmtime::Trap`") no longer works as written. The trapline change flattens every guest-call failure outside enable into a fresh error: `trapped(op, step, trap)` in `crates/torchsnap-core/src/wasm/runtime/instance.rs` (around lines 510-520) does `anyhow::anyhow!(trap.root_cause().to_string()).context(step)`, so `downcast_ref::<wasmtime::Trap>()` or `find_source` on what search, execute, handle_message, run_task, shortcut_pressed and on_setting_changed return is always None. The enable path (`guest_trapped`, around 526-531) keeps the chain, so the two paths differ. That also breaks ADR 0095 ("a cause is never flattened into a String on the way"). With the console off the `trap` field is not written either (see the host log mirror todo), so the original error exists nowhere.

Fix, landing with this todo: return a typed error, for example `#[derive(thiserror::Error)] #[error("{step}: {root_cause}")] struct GuestCallFailed { step: &'static str, root_cause: String, trap: Option<wasmtime::Trap> }` with an `is_trap()` accessor. The Display stays the one-line footer Jakob decided on 2026-11-17 10:39 (the step and the trap cause), and the backtrace is not exposed as `source()`. Detection of a poisoned instance goes through this type, not a string match on "wasm trap:".

Test: with the trapping-execute fixture, `execute()` returns an error whose `find_source::<GuestCallFailed>()` has `trap == Some(Trap::UnreachableCodeReached)`, while `format!("{e:#}")` stays the one-line footer text.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): a gadget whose call crashes is turned off automatically, and the launcher shows "<gadget> crashed and was turned off" like the notice for gadgets that fail to load, with the crash reason in the developer console. Turning it on again in Settings starts a fresh instance. No silent restart.

## Relations

- Relates to: [Keep a panicking gadget from aborting the whole search and execute pipeline](01KWG1PH0QCDQTARA5JCW7ABYK-keep-a-panicking-gadget-from-aborting-the-whole-search-and-execute.md), host-side panics while running gadget code. This todo covers failures inside the component.
- Relates to: [Mutex-poisoning `expect`s turn one panic into a permanent cascade](01KWFZ4KKAQ7SPWNM2NCKET1GE-mutex-poisoning-expect-s-turn-one-panic-into-a-permanent-cascade.md), host panics that poison the store mutex
