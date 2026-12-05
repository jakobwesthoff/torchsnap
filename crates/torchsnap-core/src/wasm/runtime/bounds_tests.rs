// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Guest bounds, end to end
//
// Drives the `bounds-gadget` fixture through a real runtime. The
// fixture misuses its `search` export on a query keyword; each test
// checks that the host stops it and says why.
// =========================================================

use std::sync::Arc;

use crate::wasm::logging::channel::LogContext;

use super::WasmRuntime;
use super::instance::{GuestCallFailed, WasmGadgetInstance, is_guest_call_failure};
use super::limits::GuestLimits;
use super::state::GadgetState;

const BOUNDS_GADGET_WASM: &[u8] =
    include_bytes!("../../../tests/fixtures/bounds-gadget/bounds_gadget.wasm");

const MIB: usize = 1024 * 1024;

/// An instance of the fixture under `limits`.
fn instance_under(limits: GuestLimits) -> (Arc<WasmRuntime>, WasmGadgetInstance) {
    let runtime = WasmRuntime::with_limits(limits).expect("runtime construction succeeds");
    let component = runtime
        .compile(BOUNDS_GADGET_WASM)
        .expect("compile the bounds fixture");
    let caps = GadgetState::default_for_test().caps().clone();
    let instance = runtime
        .instantiate(
            "bounds-gadget",
            &component,
            &LogContext::test_context(),
            caps,
        )
        .expect("instantiate the bounds fixture");
    (runtime, instance)
}

fn search(instance: &WasmGadgetInstance, query: &str) -> anyhow::Result<()> {
    instance.search(query, None).map(|_| ())
}

/// The failed call behind `error`.
fn failed_call(error: &anyhow::Error) -> &GuestCallFailed {
    error
        .chain()
        .find_map(|link| link.downcast_ref::<GuestCallFailed>())
        .unwrap_or_else(|| panic!("not a failed guest call: {error:#}"))
}

// =========================================================
// Memory
// =========================================================

#[test]
fn growing_past_the_memory_limit_fails_the_call() {
    let (_runtime, instance) = instance_under(GuestLimits {
        memory_bytes: 64 * MIB,
        ..GuestLimits::default()
    });

    let error = search(&instance, "grow").expect_err("512 MiB is past a 64 MiB limit");

    assert!(is_guest_call_failure(&error), "{error:#}");
}

#[test]
fn growing_below_the_memory_limit_succeeds() {
    let (_runtime, instance) = instance_under(GuestLimits {
        memory_bytes: 64 * MIB,
        ..GuestLimits::default()
    });

    search(&instance, "grow-ok").expect("8 MiB is below a 64 MiB limit");
}

// =========================================================
// Hostcall fuel: what the host copies out of the guest in one lift
// =========================================================

#[test]
fn the_store_gets_the_hostcall_fuel_of_the_limits() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let fuel = instance
        .store
        .lock()
        .expect("store not poisoned")
        .hostcall_fuel();

    assert_eq!(fuel, 48 * MIB);
}

#[test]
fn a_result_of_94_mib_is_past_the_hostcall_fuel() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let error = search(&instance, "bulk").expect_err("94 MiB lifted is past 48 MiB");

    assert!(is_guest_call_failure(&error), "{error:#}");
    assert!(
        format!("{:#}", failed_call(&error).cause()).contains("hostcall"),
        "{:#}",
        failed_call(&error).cause()
    );
}

#[test]
fn a_million_aliased_titles_are_past_the_hostcall_fuel() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    let error = search(&instance, "alias").expect_err("64 GiB lifted is past 48 MiB");

    assert!(is_guest_call_failure(&error), "{error:#}");
}

#[test]
fn a_failed_lift_leaves_the_instance_unusable() {
    let (_runtime, instance) = instance_under(GuestLimits::default());
    search(&instance, "bulk").expect_err("past the hostcall fuel");

    let error = search(&instance, "grow-ok").expect_err("the store is poisoned");

    assert_eq!(
        failed_call(&error).trap(),
        Some(wasmtime::Trap::CannotEnterComponent)
    );
}

#[test]
fn the_hostcall_fuel_starts_afresh_for_each_lift() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    // 30 MiB each, 60 MiB together: past 48 MiB if the budget were kept
    // across calls or lifts.
    search(&instance, "fill30").expect("first result of 30 MiB");
    search(&instance, "fill30").expect("second result of 30 MiB");
}

#[test]
fn two_host_calls_of_30_mib_in_one_export_call_both_get_the_whole_budget() {
    let (_runtime, instance) = instance_under(GuestLimits::default());

    search(&instance, "clip2").expect("two clipboard writes of 30 MiB each");
}
