// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn limiter(budget: usize) -> GuestLimiter {
    GuestLimiter::new(&GuestLimits {
        memory_bytes: budget,
        ..GuestLimits::default()
    })
}

#[test]
fn the_defaults_are_the_first_values() {
    let limits = GuestLimits::default();
    assert_eq!(limits.memory_bytes, 256 * 1024 * 1024);
    assert_eq!(limits.hostcall_fuel, 48 * 1024 * 1024);
}

#[test]
fn a_call_is_reported_slow_at_2_or_10_s_and_stopped_at_60_or_120_s() {
    let limits = GuestLimits::default();
    assert_eq!(
        limits.slow_after(CallClass::Quick),
        Some(Duration::from_secs(2))
    );
    assert_eq!(
        limits.slow_after(CallClass::Long),
        Some(Duration::from_secs(10))
    );
    assert_eq!(limits.limit(CallClass::Quick), Duration::from_secs(60));
    assert_eq!(limits.limit(CallClass::Long), Duration::from_secs(120));
    assert_eq!(limits.tick, Duration::from_millis(50));
    assert_eq!(limits.host_allowance, Duration::from_secs(30));
}

#[test]
fn only_a_long_call_may_spend_5_minutes_on_fts5_rebuilds() {
    let limits = GuestLimits::default();

    assert_eq!(limits.rebuild, Duration::from_secs(300));
    assert_eq!(
        limits.rebuild_for(CallClass::Long),
        Duration::from_secs(300)
    );
    assert_eq!(limits.rebuild_for(CallClass::Quick), Duration::ZERO);
    assert_eq!(limits.rebuild_for(CallClass::Teardown), Duration::ZERO);
}

#[test]
fn the_time_for_rebuilds_is_the_one_a_call_of_the_limits_chooses() {
    let limits = GuestLimits {
        rebuild: Duration::from_secs(7),
        ..GuestLimits::default()
    };

    assert_eq!(limits.rebuild_for(CallClass::Long), Duration::from_secs(7));
    assert_eq!(limits.rebuild_for(CallClass::Quick), Duration::ZERO);
}

#[test]
fn a_teardown_call_is_stopped_at_2_s_and_never_reported_slow() {
    let limits = GuestLimits::default();
    assert_eq!(limits.limit(CallClass::Teardown), Duration::from_secs(2));
    assert_eq!(limits.slow_after(CallClass::Teardown), None);
}

#[test]
fn a_deadline_never_gives_a_call_less_than_its_limit() {
    let limits = GuestLimits::default();
    // 60 s is 1 200 ticks of 50 ms; one more covers the epoch moving at
    // once.
    assert_eq!(limits.deadline_ticks(CallClass::Quick), 1_201);
    assert_eq!(limits.deadline_ticks(CallClass::Long), 2_401);
    assert_eq!(limits.deadline_ticks(CallClass::Teardown), 41);

    let uneven = GuestLimits {
        quick: Duration::from_millis(101),
        ..GuestLimits::default()
    };
    // 101 ms needs 3 ticks of 50 ms, and one more.
    assert_eq!(uneven.deadline_ticks(CallClass::Quick), 4);
}

#[test]
fn every_export_has_the_class_of_the_decision() {
    use CallClass::{Long, Quick, Teardown};
    let expected = [
        (GuestExport::Enable, Long),
        (GuestExport::Disable, Teardown),
        (GuestExport::Search, Quick),
        (GuestExport::QueryDescribe, Long),
        (GuestExport::GadgetEventsUpdate, Long),
        (GuestExport::GadgetEventsStats, Long),
        (GuestExport::UiDescribe, Quick),
        (GuestExport::UiOpen, Quick),
        (GuestExport::UiUpdate, Quick),
        (GuestExport::UiClose, Quick),
    ];
    assert_eq!(expected.len(), GuestExport::ALL.len());
    for (export, class) in expected {
        assert_eq!(export.class(), class, "{export:?}");
    }
}

#[test]
fn growth_is_charged_by_what_it_adds() {
    let mut limiter = limiter(100);
    assert!(limiter.memory_growing(0, 60, None).expect("answer"));
    assert!(limiter.memory_growing(60, 100, None).expect("answer"));
    assert!(!limiter.denied());
    assert!(!limiter.memory_growing(100, 101, None).expect("answer"));
    assert!(limiter.denied());
}

#[test]
fn several_memories_share_one_budget() {
    let mut limiter = limiter(100);
    assert!(limiter.memory_growing(0, 60, None).expect("first memory"));
    assert!(
        !limiter.memory_growing(0, 60, None).expect("second memory"),
        "the second memory must not get a budget of its own"
    );
}

#[test]
fn table_elements_are_charged_to_the_same_budget() {
    let mut limiter = limiter(800);
    assert!(limiter.table_growing(0, 100, None).expect("answer"));
    assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
}

#[test]
fn a_refusal_that_overflows_is_still_a_refusal() {
    let mut limiter = limiter(usize::MAX);
    assert!(limiter.memory_growing(0, usize::MAX, None).expect("answer"));
    assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
}

#[test]
fn the_denied_flag_resets() {
    let mut limiter = limiter(0);
    assert!(!limiter.memory_growing(0, 1, None).expect("answer"));
    limiter.reset_denied();
    assert!(!limiter.denied());
}

#[test]
fn shrinking_charges_nothing() {
    let mut limiter = limiter(10);
    assert!(limiter.memory_growing(10, 5, None).expect("answer"));
    assert!(limiter.memory_growing(0, 10, None).expect("answer"));
}

// ─── the counts wasmtime enforces through the limiter ─

/// A store whose limits are the ones a gadget instance gets.
fn limited_store() -> wasmtime::Store<GuestLimiter> {
    let mut config = wasmtime::Config::new();
    config.strategy(wasmtime::Strategy::Winch);
    let engine = wasmtime::Engine::new(&config).expect("an engine");
    let mut store = wasmtime::Store::new(&engine, limiter(usize::MAX));
    store.limiter(|limiter| limiter);
    store
}

/// A core module of `count` copies of one memory or table, as raw
/// bytes: wasmtime counts the ones a module defines when it
/// instantiates it, and a text format is not a dependency.
fn module_defining(section: u8, entry: &[u8], count: usize) -> Vec<u8> {
    let count = u8::try_from(count).expect("a count that fits one LEB128 byte");
    let size = u8::try_from(1 + entry.len() * usize::from(count))
        .expect("a section that fits one LEB128 byte");
    let mut module = vec![0, b'a', b's', b'm', 1, 0, 0, 0, section, size, count];
    for _ in 0..count {
        module.extend_from_slice(entry);
    }
    module
}

fn instantiate(store: &mut wasmtime::Store<GuestLimiter>, bytes: &[u8]) -> wasmtime::Result<()> {
    let module = wasmtime::Module::new(store.engine(), bytes)?;
    wasmtime::Instance::new(&mut *store, &module, &[]).map(drop)
}

#[test]
fn a_module_with_16_memories_instantiates_and_one_with_17_does_not() {
    // Section 5 holds memories: limits with no flags and a minimum of 0.
    let memory = [0x00, 0x00];

    instantiate(&mut limited_store(), &module_defining(5, &memory, 16))
        .expect("16 memories are within the limit");
    instantiate(&mut limited_store(), &module_defining(5, &memory, 17))
        .expect_err("17 memories are over the limit");
}

#[test]
fn a_module_with_16_tables_instantiates_and_one_with_17_does_not() {
    // Section 4 holds tables: the funcref type, then limits with no
    // flags and a minimum of 0.
    let table = [0x70, 0x00, 0x00];

    instantiate(&mut limited_store(), &module_defining(4, &table, 16))
        .expect("16 tables are within the limit");
    instantiate(&mut limited_store(), &module_defining(4, &table, 17))
        .expect_err("17 tables are over the limit");
}

#[test]
fn a_store_holds_128_instances_and_refuses_the_129th() {
    let mut store = limited_store();
    // The smallest valid core module: the magic number and version.
    let empty = wasmtime::Module::new(store.engine(), [0, b'a', b's', b'm', 1, 0, 0, 0])
        .expect("an empty module");

    for held in 0..128 {
        wasmtime::Instance::new(&mut store, &empty, &[])
            .unwrap_or_else(|e| panic!("instance {held} is within the limit: {e}"));
    }

    wasmtime::Instance::new(&mut store, &empty, &[])
        .expect_err("the 129th instance is over the limit");
}
