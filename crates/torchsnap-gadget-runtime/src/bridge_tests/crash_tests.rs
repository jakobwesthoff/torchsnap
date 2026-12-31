// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A trap tears the instance down, and what the bridge tells the host.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

/// The level and text of every `gadget.bridge` record of `collector`.
fn bridge_records(collector: &torchsnap_base::console::Collector) -> Vec<(Level, String)> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.bridge")
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

/// A minimal gadget whose start runs `during_start` before its instance
/// exists, the window in which the database opens, and its records.
fn records_of_a_start_that_runs(
    during_start: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
) -> Vec<(Level, String)> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(during_start));
    Gadget::enable(&bridge).expect("enables");
    bridge.disable();
    bridge_records(&collector)
}

/// A gadget whose `enable()` failed, and its records.
fn failed_start() -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("failing-enable-gadget", tmp.path());
    Gadget::enable(&bridge).expect_err("the fixture's enable fails");
    (bridge, collector)
}

// =========================================================
// A crashed gadget turns itself off
// =========================================================

/// The fixture, enabled, with a crash hook that records its causes.
fn crashing_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, Causes) {
    let (crash_hook, causes) = recording_hook();
    let (bridge, _instance) = enabled_trapping_calls_linked(tmp, |links| HostLinks {
        crash_hook,
        ..links
    });
    (bridge, causes)
}

/// The records of a trap that turns the gadget off are one operation:
/// the fail record of the call and the `gadget.crash` record carry its id,
/// so the operation chip finds both.
#[test]
fn the_crash_record_carries_the_operation_of_the_call_that_trapped() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) =
        test_bridge_collecting_linked("trapping-calls-gadget", tmp.path(), |links| HostLinks {
            crash_hook: Arc::new(|_cause, _op| true),
            ..links
        });
    bridge.enable().expect("the fixture enables");

    bridge.execute("trap", None).expect_err("the call traps");

    let records = collector.records();
    let failed = records
        .iter()
        .find(|record| record.target != "gadget.crash" && record.level == Level::Error)
        .expect("the trapped call writes its fail record");
    let crash = records
        .iter()
        .find(|record| record.target == "gadget.crash")
        .expect("the crash is written");
    assert!(failed.op.is_some(), "the fail record has an operation");
    assert_eq!(crash.op, failed.op);
}

/// The gadget crashed once: its instance is gone, the host heard
/// of it once, and no lane is left.
fn assert_turned_off(bridge: &WasmGadgetBridge, causes: &Causes) {
    assert!(
        !bridge.instance_is_some(),
        "the crashed instance is dropped"
    );
    let causes = causes.lock().expect("not poisoned");
    assert_eq!(causes.len(), 1, "the host hears of the crash once");
    assert!(causes[0].contains("unreachable"), "{}", causes[0]);
    assert!(
        bridge.lane().is_none(),
        "no lane is left, so no timer of the gadget runs"
    );
}

fn a_trap_turns_the_gadget_off(call: impl FnOnce(&WasmGadgetBridge)) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());

    call(&bridge);

    assert_turned_off(&bridge, &causes);
}

#[test]
fn a_trap_in_search_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        assert!(
            bridge
                .search("trap", None, SearchOrder::of_a_first_search())
                .is_none()
        );
    });
}

#[test]
fn a_trap_in_execute_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        bridge.execute("trap", None).expect_err("the call traps");
    });
}

#[test]
fn a_trap_in_a_shortcut_press_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        bridge
            .handle_shortcut("trap", None)
            .expect_err("the call traps");
    });
}

#[test]
fn a_trap_in_a_setting_change_turns_the_gadget_off() {
    a_trap_turns_the_gadget_off(|bridge| {
        // The change is queued and the call runs on the lane's thread.
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        bridge.setting_changed("trap", serde_json::json!(1));
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    });
}

#[test]
fn an_error_the_gadget_returns_is_no_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());

    bridge
        .handle_shortcut("anything", None)
        .expect_err("the fixture answers every press with an error");

    assert!(bridge.instance_is_some());
    assert!(causes.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_call_after_the_crash_neither_runs_nor_reports_again() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        bridge
            .search("again", None, SearchOrder::of_a_first_search())
            .is_none()
    );
    bridge
        .execute("again", None)
        .expect_err("no instance is left");

    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

#[test]
fn a_gadget_enables_again_with_a_fresh_instance_after_a_crash() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    bridge.enable().expect("the gadget enables again");

    let instance = bridge.current_instance().expect("a new instance");
    let count = instance
        .probe("count", "{}")
        .expect("the new instance is enterable")
        .expect("the gadget answers");
    assert_eq!(count, "1", "the new instance counts its own enables");
    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
}

#[test]
fn a_search_that_waits_behind_a_trapping_enable_leaves_the_failure_to_enable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (crash_hook, causes) = recording_hook();
    let bridge = test_bridge_linked("trapping-calls-gadget", tmp.path(), |links| HostLinks {
        crash_hook,
        ..links
    })
    .expect("bridge");
    // `enable()` stores the instance before the guest's `enable()` runs.
    // The guest traps there, which poisons the store, and a search that
    // waited for the store then enters the poisoned instance.
    let instance = bridge.ensure_instance().expect("instantiate");
    instance
        .update(&[act("trap")])
        .expect_err("the guest traps");

    assert!(
        bridge
            .search("anything", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        causes.lock().expect("not poisoned").is_empty(),
        "the failed enable owns the failure, not the search that came after it"
    );
    assert!(
        bridge.instance_is_some(),
        "enable() takes the instance down itself"
    );
}

#[test]
fn a_re_enable_between_the_teardown_and_the_hook_keeps_its_instance_and_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    // The hook calls back into the bridge it is built into.
    let bridge = Arc::new_cyclic(|in_hook: &std::sync::Weak<WasmGadgetBridge>| {
        let in_hook = in_hook.clone();
        test_bridge_linked("trapping-calls-gadget", tmp.path(), |links| HostLinks {
            crash_hook: Arc::new(move |_cause, _op| {
                if let Some(bridge) = in_hook.upgrade() {
                    bridge.enable().expect("the gadget enables again");
                }
                true
            }),
            ..links
        })
        .expect("bridge")
    });
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(bridge.instance_is_some(), "the new instance stays");
    assert!(bridge.lane().is_some(), "the new instance has its lane");
}

#[test]
fn a_crash_the_host_declines_is_written_without_saying_it_was_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let links = HostLinks {
        crash_hook: Arc::new(|_cause, _op| false),
        ..unheard_links(&source, context)
    };
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let record = collector
        .records()
        .into_iter()
        .find(|record| record.target == "gadget.crash")
        .expect("the crash is written");
    assert_eq!(record.message, "Trapping-Calls Test Gadget crashed");
}

#[test]
fn a_crash_writes_one_record_with_the_cause_and_the_backtrace() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let links = HostLinks {
        crash_hook: Arc::new(|_cause, _op| true),
        ..unheard_links(&source, context)
    };
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        links,
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let crashes: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.crash")
        .collect();
    assert_eq!(crashes.len(), 1, "one crash record");
    let record = &crashes[0];
    assert_eq!(record.level, Level::Error);
    assert_eq!(
        record.message,
        "Trapping-Calls Test Gadget crashed and was turned off"
    );
    let field = |name: &str| {
        record
            .fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.to_string())
            .unwrap_or_else(|| panic!("the record has the field {name}"))
    };
    assert!(
        field("cause").contains("call the gadget's query.answer(): wasm trap"),
        "{}",
        field("cause")
    );
    assert!(
        field("trap").contains("wasm backtrace"),
        "{}",
        field("trap")
    );
}

#[test]
fn a_crash_releases_what_the_host_gave_the_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _causes) = crashing_bridge(tmp.path());
    let instance = bridge.current_instance().expect("enabled");
    assert!(instance.with_state_mut(|state| state.gadget_source.is_some()));

    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        instance.with_state_mut(|state| state.gadget_source.is_none()),
        "clear_caps ran on the crashed instance"
    );
}

#[test]
fn a_stale_instance_cannot_tear_down_its_successor() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, causes) = crashing_bridge(tmp.path());
    let old = bridge.current_instance().expect("enabled");
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );
    bridge.enable().expect("the gadget enables again");
    let fresh = bridge.current_instance().expect("a new instance");
    let error = old
        .update(&[act("again")])
        .expect_err("the old store is poisoned");

    assert!(!bridge.slot.quarantine(&old, &error));
    let reported: anyhow::Result<()> = bridge.guest_result(&old, Err(error));

    assert!(reported.is_err(), "the caller still sees the error");
    let stored = bridge.current_instance().expect("the new instance stays");
    assert!(Arc::ptr_eq(&stored, &fresh));
    assert_eq!(causes.lock().expect("not poisoned").len(), 1);
    assert!(bridge.lane().is_some(), "the new instance keeps its lane");
}

#[test]
fn a_crash_and_a_disable_at_once_tear_down_at_most_once() {
    for _ in 0..50 {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());

        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(
                    bridge
                        .search("trap", None, SearchOrder::of_a_first_search())
                        .is_none()
                );
            });
            scope.spawn(|| bridge.disable());
        });

        assert!(!bridge.instance_is_some());
        let heard = causes.lock().expect("not poisoned").len();
        assert!(heard <= 1, "the host heard of the crash {heard} times");
    }
}

#[test]
fn calls_that_find_the_slot_empty_after_a_crash_are_no_bug() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        test_runtime(),
        unheard_links(&source, context),
        source,
        tmp.path(),
        compile_cache,
        test_caps(),
    )
    .expect("bridge");
    bridge.enable().expect("the fixture enables");
    assert!(
        bridge
            .search("trap", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    assert!(
        bridge
            .search("again", None, SearchOrder::of_a_first_search())
            .is_none()
    );

    let bridge_errors = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.bridge" && record.level == Level::Error)
        .count();
    assert_eq!(bridge_errors, 0);
}

// =========================================================
// Calls that find no instance
// =========================================================

#[test]
fn a_search_dispatched_while_the_gadget_starts_writes_nothing() {
    let records = records_of_a_start_that_runs(|bridge| {
        assert!(Gadget::search(bridge, "x", None, SearchOrder::of_a_first_search()).is_none());
    });
    assert_eq!(records, []);
}

#[test]
fn a_stats_call_dispatched_while_the_gadget_starts_writes_a_debug_record() {
    let records = records_of_a_start_that_runs(|bridge| {
        assert!(Gadget::stats(bridge, "item").is_err());
    });
    assert_eq!(
        records,
        [(
            Level::Debug,
            "stats() dispatched while the gadget starts".to_owned()
        )]
    );
}

#[test]
fn a_search_after_a_failed_start_writes_nothing() {
    let (bridge, collector) = failed_start();
    assert!(Gadget::search(&bridge, "x", None, SearchOrder::of_a_first_search()).is_none());
    assert_eq!(bridge_records(&collector), []);
}

#[test]
fn a_stats_call_after_a_failed_start_writes_a_debug_record() {
    let (bridge, collector) = failed_start();
    assert!(Gadget::stats(&bridge, "item").is_err());
    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Debug,
            "stats() dispatched after the gadget failed to start".to_owned()
        )]
    );
}

#[test]
fn a_call_after_a_crash_writes_a_debug_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("trapping-calls-gadget", tmp.path());
    Gadget::enable(&bridge).expect("the fixture enables");
    assert!(Gadget::search(&bridge, "trap", None, SearchOrder::of_a_first_search()).is_none());

    assert!(Gadget::stats(&bridge, "item").is_err());

    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Debug,
            "stats() dispatched on a crashed gadget".to_owned()
        )]
    );
}

#[test]
fn a_search_of_a_gadget_that_was_never_started_writes_the_bug_record() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());

    assert!(Gadget::search(&bridge, "x", None, SearchOrder::of_a_first_search()).is_none());

    assert_eq!(
        bridge_records(&collector),
        [(
            Level::Error,
            "bug: search() dispatched on disabled gadget".to_owned()
        )]
    );
}
