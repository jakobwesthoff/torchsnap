// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::{SlotChange, SlotLinks, build_slot, find_dispatch_target};
use crate::test_support::mock_gadget::lone_slot_links;
use crate::test_support::mock_gadget::{MockGadget, gadget_slots, test_slot};
use crate::test_support::recording_gadget::{
    Fixture, RecordingGadget, fixture, fixture_logging_to, setting,
};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget as _;
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatusStore, NotRunning};

#[test]
fn a_gadget_that_started_gets_an_order_and_one_that_stopped_loses_it() {
    let first = test_slot(Arc::new(MockGadget::new("first")), GadgetSourceKind::User);
    let second = test_slot(Arc::new(MockGadget::new("second")), GadgetSourceKind::User);

    first.running.store(true, Ordering::SeqCst);
    first.note_start();
    second.running.store(true, Ordering::SeqCst);
    second.note_start();
    let (one, two) = (
        first.start_order.load(Ordering::SeqCst),
        second.start_order.load(Ordering::SeqCst),
    );
    assert!(one > 0 && two > one, "{one} then {two}");

    first.note_start();
    assert_eq!(
        first.start_order.load(Ordering::SeqCst),
        one,
        "kept while it runs"
    );
    first.running.store(false, Ordering::SeqCst);
    first.note_start();
    assert_eq!(first.start_order.load(Ordering::SeqCst), 0);
}

#[test]
fn a_gadget_that_starts_or_stops_announces_the_change_and_a_setting_change_does_not() {
    let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);
    let mut records = slot.status.subscribe();
    let mut announced = || {
        let changed = records.has_changed().expect("the slot holds the store");
        records.mark_unchanged();
        changed
    };

    slot.start();
    assert!(announced(), "it runs now");

    slot.submit(SlotChange::Setting("theme".into()), serde_json::Value::Null);
    assert!(!announced(), "it ran before");

    slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
    assert!(announced(), "it stopped");
}

#[test]
fn starting_a_slot_notes_its_place_and_switching_it_off_clears_it() {
    let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);

    slot.start();
    assert!(slot.running.load(Ordering::SeqCst));
    assert!(slot.start_order.load(Ordering::SeqCst) > 0);

    slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
    assert_eq!(slot.start_order.load(Ordering::SeqCst), 0);
}

// =======================================================
// Dispatch target (execute, settings page items)
// =======================================================

#[test]
fn dispatch_target_is_the_enabled_gadget_with_that_id() {
    let slots = gadget_slots(vec![MockGadget::new("calc"), MockGadget::new("emoji")]);
    let slot = find_dispatch_target(&slots, &gid("emoji")).expect("emoji is enabled");
    assert_eq!(slot.gadget.id(), "emoji");
}

#[test]
fn dispatch_target_rejects_an_unknown_gadget() {
    let slots = gadget_slots(vec![MockGadget::new("calc")]);
    let err = find_dispatch_target(&slots, &gid("emoji"))
        .err()
        .expect("no such gadget");
    assert!(err.to_string().contains("unknown gadget source: emoji"));
}

// A gadget can be disabled between the search that listed its entry
// and the user pressing Enter, or while its custom view is mounted.
// Disabling tears down a WASM gadget's runtime state, so the host
// refuses the call instead of reaching into it.
#[test]
fn dispatch_target_rejects_a_disabled_gadget() {
    let slots = gadget_slots(vec![MockGadget::new("calc").with_enabled(false)]);
    let err = find_dispatch_target(&slots, &gid("calc"))
        .err()
        .expect("calc is disabled");
    assert!(err.to_string().contains("gadget `calc` is disabled"));
}

// =======================================================
// GadgetSourceKind plumbing through the slot
// =======================================================

/// Every variant must survive `build_slot`. The
/// field drives the source badge of the Gadgets page, so a slot
/// that silently dropped the kind would present the
/// wrong origin to the user.
#[test]
fn slot_preserves_every_source_kind_variant() {
    for kind in [
        GadgetSourceKind::System,
        GadgetSourceKind::User,
        GadgetSourceKind::Dev,
    ] {
        let slot = test_slot(Arc::new(MockGadget::new("probe")), kind);
        assert_eq!(slot.source_kind, kind);
    }
}

// -------------------------------------------------------
// Gadget construction
// -------------------------------------------------------

#[test]
fn a_constructed_gadget_becomes_a_slot_reporting_to_the_host() {
    let status = Arc::new(GadgetStatusStore::default());
    let (shortcut_signal, mut shortcut_signals) = mpsc::channel(1);

    let slot = build_slot(
        &gid("weather"),
        GadgetSourceKind::Dev,
        SlotLinks {
            status: Arc::clone(&status),
            shortcut_signal,
            ..lone_slot_links()
        },
        Collector::new(false).log(),
        |_links| Ok(Arc::new(MockGadget::new("weather"))),
    )
    .expect("a succeeding factory yields a slot");

    assert_eq!(slot.gadget.id(), "weather");
    assert_eq!(slot.source_kind, GadgetSourceKind::Dev);
    assert!(Arc::ptr_eq(&slot.status, &status));
    slot.shortcut_signal
        .try_send(())
        .expect("the slot holds the host's sender");
    assert!(shortcut_signals.try_recv().is_ok());
}

// ---------------------------------------------------
// route_setting_key
// ---------------------------------------------------

#[test]
fn a_launch_start_keeps_what_turning_a_gadget_on_clears() {
    let f = fixture(RecordingGadget::default(), true);
    f.status.set_problem(&gid("recorder"), Some("stale".into()));

    f.slot.start();
    assert_eq!(f.status.problems().len(), 1);

    f.slot
        .submit(SlotChange::Enabled, serde_json::Value::Bool(false));
    f.slot
        .submit(SlotChange::Enabled, serde_json::Value::Bool(true));
    assert!(f.status.problems().is_empty());
}

// ---------------------------------------------------
// A panicking gadget
// ---------------------------------------------------

#[test]
fn a_gadget_runs_its_setting_change_inside_a_recovery_scope() {
    let fixture = fixture(RecordingGadget::default(), true);

    fixture.slot.submit(setting("any"), json!(1));

    // The panic hook reads the scope to tell this recovered panic
    // from a crash.
    assert!(
        !torchsnap_base::panics::is_recovering(),
        "the scope has ended"
    );
    assert_eq!(
        *fixture.gadget.in_scope.lock().expect("not poisoned"),
        [true]
    );
}

#[test]
fn a_panic_in_setting_changed_leaves_the_slot_delivering() {
    let fixture = fixture(
        RecordingGadget {
            panic_on_setting: Some("boom"),
            ..RecordingGadget::default()
        },
        true,
    );

    fixture.slot.submit(setting("boom"), json!(1));
    fixture.slot.submit(setting("after"), json!(2));

    assert_eq!(
        fixture.setting_changes(),
        vec![
            ("boom".to_string(), json!(1)),
            ("after".to_string(), json!(2))
        ]
    );
}

#[test]
fn a_panic_in_setting_changed_writes_one_error_about_its_gadget() {
    let collector = Collector::new(true);
    let fixture = fixture_logging_to(
        RecordingGadget {
            panic_on_setting: Some("boom"),
            ..RecordingGadget::default()
        },
        true,
        collector.log(),
    );

    fixture.slot.submit(setting("boom"), json!(1));

    let records: Vec<_> = collector.records().into_iter().skip(1).collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
    assert!(
        records[0].message.contains("gadget bug in setting_changed"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_panic_keeps_the_rest_of_its_batch() {
    let fixture = fixture(
        RecordingGadget {
            panic_on_setting: Some("boom"),
            ..RecordingGadget::default()
        },
        true,
    );

    // Queued together, so one drain handles all three in order.
    fixture.slot.dispatcher.enqueue(setting("boom"), json!(1));
    fixture.slot.dispatcher.enqueue(setting("after"), json!(2));
    fixture.slot.submit(setting("last"), json!(3));

    let keys: Vec<String> = fixture
        .setting_changes()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(keys, ["boom", "after", "last"]);
}

// ---------------------------------------------------
// One caller at a time
// ---------------------------------------------------

#[test]
fn switching_a_running_gadget_off_stops_it_and_signals_the_shortcut_reactor() {
    let mut f = fixture(RecordingGadget::default(), true).already_running();

    f.slot.submit(SlotChange::Enabled, json!(false));

    assert_eq!(f.disables(), 1);
    assert!(!f.slot.is_enabled());
    assert_eq!(f.take_shortcut_signals(), 1);
}

#[test]
fn switching_a_stopped_gadget_on_starts_it_and_signals_the_shortcut_reactor() {
    let mut f = fixture(RecordingGadget::default(), false);

    f.slot.submit(SlotChange::Enabled, json!(true));

    assert_eq!(f.enables(), 1);
    assert!(f.slot.is_enabled());
    assert_eq!(f.take_shortcut_signals(), 1);
}

#[test]
fn an_enabled_value_that_is_not_a_bool_counts_as_on() {
    let f = fixture(RecordingGadget::default(), false);

    f.slot.submit(SlotChange::Enabled, json!("yes"));

    assert_eq!(f.enables(), 1);
    assert!(f.slot.is_enabled());
}

#[test]
fn a_failed_start_is_recorded_with_the_hosts_failures() {
    let gadget = RecordingGadget {
        fail_enable: true,
        ..RecordingGadget::default()
    };
    let f = fixture(gadget, false);

    f.slot.submit(SlotChange::Enabled, json!(true));

    assert!(!f.slot.is_enabled());
    assert_eq!(
        f.status
            .enable_failures()
            .get("recorder")
            .map(String::as_str),
        Some("no display")
    );
}

#[test]
fn a_setting_change_reaches_the_gadget_by_its_relative_key() {
    let mut f = fixture(RecordingGadget::default(), true);

    f.slot.submit(setting("theme"), json!("dark"));

    assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
    assert_eq!(f.take_shortcut_signals(), 0);
}

#[test]
fn setting_changes_arrive_in_the_order_they_were_made() {
    let f = fixture(RecordingGadget::default(), true);

    f.slot.submit(setting("theme"), json!("dark"));
    f.slot.submit(setting("limit"), json!(10));

    assert_eq!(
        f.setting_changes(),
        [
            ("theme".to_string(), json!("dark")),
            ("limit".to_string(), json!(10)),
        ]
    );
}

// ---------------------------------------------------
// A second caller while a change is being delivered
//
// The drainer runs on its own thread and is held in the
// gadget; the test thread is the second caller.
// ---------------------------------------------------

#[test]
fn a_setting_changed_while_another_is_delivered_follows_it() {
    let (gadget, control) = RecordingGadget::default().with_setting_gate();
    let f = fixture(gadget, true);

    let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
    control.wait_until_started();
    f.slot.submit(setting("limit"), json!(10));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(
        f.setting_changes(),
        [
            ("theme".to_string(), json!("dark")),
            ("limit".to_string(), json!(10)),
        ]
    );
}

#[test]
fn a_switch_off_while_the_gadget_starts_stops_it_afterwards() {
    let (gadget, control) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, false);

    let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
    control.wait_until_started();
    f.slot.submit(SlotChange::Enabled, json!(false));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(f.enables(), 1);
    assert_eq!(f.disables(), 1);
    assert!(!f.slot.is_enabled());
}

/// Why the gadget of `f` does not run, as its status says it.
fn not_running(f: &Fixture) -> Option<NotRunning> {
    let records = f.status.subscribe();
    let record = records.borrow().get(f.gadget.id()).cloned();
    record.and_then(|record| record.not_running)
}

#[test]
fn a_gadgets_status_says_that_it_starts_for_as_long_as_enable_runs() {
    for way in ["launch", "switch", "restart", "retry"] {
        let (gadget, gate) = RecordingGadget::default().with_enable_gate();
        let (f, change, value) = match way {
            "launch" => (fixture(gadget, true), SlotChange::Start, json!(null)),
            "switch" => (fixture(gadget, false), SlotChange::Enabled, json!(true)),
            "restart" => {
                let f = fixture(gadget, true).already_running();
                f.slot.restart_due.store(true, Ordering::SeqCst);
                (f, SlotChange::Restart, json!(null))
            }
            _ => {
                let f = fixture(gadget, true);
                f.status
                    .failed_to_start(f.gadget.id(), "no clipboard".into());
                (f, SlotChange::Enabled, json!(true))
            }
        };

        let starting = f.submit_on_thread(change, value);
        gate.wait_until_started();
        assert_eq!(not_running(&f), Some(NotRunning::Starting), "{way}");
        gate.release();
        starting.join().expect("the start thread ends");

        assert_eq!(not_running(&f), None, "{way}");
    }
}

#[test]
fn a_start_that_panics_leaves_no_gadget_starting() {
    let f = fixture(
        RecordingGadget {
            panic_on_enable: true,
            ..RecordingGadget::default()
        },
        true,
    );

    f.slot.start();

    assert_eq!(not_running(&f), None);
}

// A switch and a setting change land in one queue; whichever
// caller drains it must handle both kinds.

#[test]
fn a_setting_changed_while_the_gadget_starts_reaches_it() {
    let (gadget, control) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, false);

    let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
    control.wait_until_started();
    f.slot.submit(setting("theme"), json!("dark"));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
}

#[test]
fn a_retry_that_lands_while_a_setting_is_delivered_starts_the_gadget() {
    let (gadget, control) = RecordingGadget::default().with_setting_gate();
    let f = fixture(gadget, false);

    let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
    control.wait_until_started();
    f.slot.submit(SlotChange::Enabled, json!(true));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(f.enables(), 1);
    assert!(f.slot.is_enabled());
    assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
}

#[test]
fn a_switch_off_that_lands_while_a_setting_is_delivered_stops_the_gadget() {
    let (gadget, control) = RecordingGadget::default().with_setting_gate();
    let f = fixture(gadget, true).already_running();

    let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
    control.wait_until_started();
    f.slot.submit(SlotChange::Enabled, json!(false));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(f.disables(), 1);
    assert!(!f.slot.is_enabled());
    assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
}

#[test]
fn a_gadget_setting_named_like_the_switch_stays_a_setting() {
    let (gadget, control) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, false);

    let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
    control.wait_until_started();
    f.slot.submit(setting("enabled.recorder"), json!(false));
    control.release();
    drainer.join().expect("the drainer finishes");

    assert!(f.slot.is_enabled());
    assert_eq!(f.disables(), 0);
    assert_eq!(
        f.setting_changes(),
        [("enabled.recorder".to_string(), json!(false))]
    );
}

#[test]
fn the_shortcut_signal_follows_a_switch_applied_by_another_caller() {
    let (gadget, control) = RecordingGadget::default().with_setting_gate();
    let mut f = fixture(gadget, true).already_running();

    let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
    control.wait_until_started();
    f.slot.submit(SlotChange::Enabled, json!(false));
    let before_the_switch_applied = f.take_shortcut_signals();
    control.release();
    drainer.join().expect("the drainer finishes");

    assert_eq!(before_the_switch_applied, 0);
    assert_eq!(f.disables(), 1);
    assert_eq!(f.take_shortcut_signals(), 1);
}

// ---------------------------------------------------
// Start and quit go through the slot
// ---------------------------------------------------

#[test]
fn the_start_enables_a_gadget_that_is_switched_on() {
    let f = fixture(RecordingGadget::default(), true);

    f.slot.start();

    assert_eq!(f.enables(), 1);
}

#[test]
fn a_switch_off_during_the_startup_enable_waits_for_it() {
    let (gadget, control) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, true);

    let starter = f.start_on_thread();
    control.wait_until_started();
    f.slot.submit(SlotChange::Enabled, json!(false));
    control.release();
    starter.join().expect("the starter finishes");

    assert_eq!(
        f.events(),
        ["enable-start", "enable-end", "disable-start", "disable-end"]
    );
    assert_eq!(f.max_in_flight(), 1);
}

#[test]
fn a_switch_off_before_the_start_ran_is_not_undone_by_it() {
    let f = fixture(RecordingGadget::default(), true);

    f.slot.submit(SlotChange::Enabled, json!(false));
    f.slot.start();

    assert_eq!(f.enables(), 0);
}

#[test]
fn off_on_and_start_enable_the_gadget_once() {
    let f = fixture(RecordingGadget::default(), true);

    f.slot.submit(SlotChange::Enabled, json!(false));
    f.slot.submit(SlotChange::Enabled, json!(true));
    f.slot.start();

    assert_eq!(f.enables(), 1);
}

#[test]
fn a_failed_start_is_recorded_and_signals_the_reactor() {
    let mut f = fixture(
        RecordingGadget {
            fail_enable: true,
            ..RecordingGadget::default()
        },
        true,
    );

    f.slot.start();

    assert!(!f.slot.is_enabled());
    assert_eq!(f.status.enable_failures().len(), 1);
    assert_eq!(f.take_shortcut_signals(), 1);
}

mod through_a_host {
    use crate::test_support::host_fixture::*;
    use torchsnap_gadget_manifest::test_support::gid;

    // =========================================================
    // Crashes and starts of registered gadgets
    // =========================================================

    #[test]
    fn every_gadget_gets_a_handle_for_the_hosts_notes_about_it() {
        let mut fixture = fixture();
        let probe = register_crasher(&mut fixture);
        let notes = probe
            .notes
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the host handed the gadget its notes");

        notes.set(
            torchsnap_gadget_services::host_api::gadget_status::HostNoteKind::SlowCall,
            "Its calls are slow",
        );
        let shown: Vec<String> = torchsnap_gadget_services::host_api::gadget_status::notes_of(
            &fixture.host.status,
            &gid("crasher"),
        )
        .into_iter()
        .map(|(_, text)| text)
        .collect();
        assert_eq!(shown, ["Its calls are slow"]);
    }
}
