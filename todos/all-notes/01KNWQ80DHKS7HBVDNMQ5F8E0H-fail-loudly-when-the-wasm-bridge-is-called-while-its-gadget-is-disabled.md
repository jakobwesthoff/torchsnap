---
title: "Fail loudly when the WASM bridge is called while its gadget is disabled"
kind: bug
component: gadget-host
status: blocked
---
# Fail loudly when the WASM bridge is called while its gadget is disabled

`Gadget::enable` returns a `Result` and the host handles a failure, so the original problem is solved. What remains is the bridge's handling of calls that reach a disabled gadget.

## Done

- `Gadget::enable` returns `anyhow::Result<()>` (`WasmGadgetBridge::enable` in `crates/torchsnap-gadget-runtime/src/bridge/mod.rs`).
- On `Err` the host clears the slot's runtime flag and keeps the error per gadget id (`GadgetStatus::start_failure` in `crates/torchsnap-gadget-services/src/host_api/gadget_status.rs`). Settings show it, with a Retry button (ADR 0012).
- The stored `enabled.<id>` setting stays on after a failure. That is decided in ADR 0012, so the earlier idea of writing `false` back to the settings store is dropped. The toast question and the retry semantics are answered by the same two ADRs.

## Remaining: the bridge's disabled-dispatch handling

`WasmGadgetBridge::log_dispatched_while_disabled` writes a debug record for a call on a gadget that crashed, that starts or whose last start failed, and logs an `Error` with a `bug:` prefix otherwise. It does nothing else. It is called from `run_alone` (which serves `execute`, `settings_action` and the shortcut press), `stats`, `setting_changed` and `search` (2026-11-21). The test `stats_of_a_gadget_that_is_off_is_an_error` in `crates/torchsnap-gadget-runtime/src/bridge_tests/settings_tests.rs` treats a `stats` call on an off gadget as an expected error, so that path is either reachable from Settings or has to be closed as well before the assertion can go in. Once no path can reach a disabled bridge, the `bug:` branch of the helper should become `debug_assert!(false, ...)`, or `unreachable!()` in release, so a future dispatch bug fails loudly. The debug record stays: a call can reach a gadget that crashed, that starts or whose start failed without a bug in the host.

The paths into the bridge while the gadget is disabled are not closed yet. `GadgetHost::queue_setting_change` still delivers `gadgets.<id>.*` changes to a disabled slot, which logs exactly this message for every change. Fix that first.

## Relations

- Depends on: [Settings changes are delivered to disabled gadgets](01M5DQ9P07CV15003RN7F9M5NG-settings-changes-are-delivered-to-disabled-gadgets.md)
