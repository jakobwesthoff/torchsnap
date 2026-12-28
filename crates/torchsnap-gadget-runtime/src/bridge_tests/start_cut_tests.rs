// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A start that is turned off before it ends.

use super::super::*;
use super::support::*;

// =========================================================
// A direct call that runs long
// =========================================================

/// The start-looping fixture, its `enable()` running on its own thread
/// once the guest computes. Returns the bridge and what `enable()`
/// answers when it ends.
fn bridge_whose_start_loops(
    tmp: &std::path::Path,
) -> (
    Arc<WasmGadgetBridge>,
    std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let bridge = Arc::new(test_bridge("loop-at-enable", tmp).expect("bridge"));
    let (sender, answer) = std::sync::mpsc::channel();
    let starting = Arc::clone(&bridge);
    std::thread::spawn(move || {
        torchsnap_base::best_effort::discard(
            sender.send(Gadget::enable(&*starting)),
            "the test gave up waiting and dropped the receiver",
        );
    });
    let waiting_since = std::time::Instant::now();
    loop {
        let guest_runs = bridge
            .current_instance()
            .is_some_and(|instance| !instance.wait_no_calls(std::time::Duration::ZERO));
        if guest_runs {
            break;
        }
        assert!(
            waiting_since.elapsed() < std::time::Duration::from_secs(10),
            "the guest never began its start"
        );
        std::thread::yield_now();
    }
    (bridge, answer)
}

/// Expects the start to end in an error within three seconds, far
/// short of the time limit, with the instance and the lane gone.
fn assert_start_was_cut(
    bridge: &WasmGadgetBridge,
    answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
) {
    let started = answer
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("the start ran on to its time limit");
    assert!(started.is_err(), "a cut start does not enable the gadget");
    assert_start_undone(bridge);
}

/// A minimal gadget whose start runs `at_the_end` after its last guest
/// call, and its records.
fn bridge_whose_start_ends_with(
    tmp: &std::path::Path,
    at_the_end: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
) -> (WasmGadgetBridge, torchsnap_base::console::Collector) {
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp);
    let (bridge, probe) = probed(bridge);
    *probe.after_start.lock().expect("not poisoned") = Some(Box::new(at_the_end));
    (bridge, collector)
}

// =========================================================
// A start that is cut
// =========================================================

#[test]
fn abort_calls_cuts_a_call_that_runs_and_leaves_the_instance_in_place() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
    let instance = bridge.current_instance().expect("an instance");

    Gadget::abort_calls(&*bridge);

    assert!(instance.is_aborted(), "the running call is cut");
    assert!(
        bridge.instance_is_some(),
        "the disable that follows still takes the instance"
    );
    bridge.disable();
}

#[test]
fn abort_calls_leaves_an_idle_gadget_alone_so_its_disable_still_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    let instance = bridge.current_instance().expect("an instance");

    Gadget::abort_calls(&*bridge);

    assert!(
        !instance.is_aborted(),
        "an abort flag would cut the guest's disable() as well"
    );
}

#[test]
fn abort_calls_on_a_disabled_gadget_does_nothing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
    bridge.disable();

    Gadget::abort_calls(&*bridge);

    assert!(!bridge.instance_is_some());
}

#[test]
fn a_switch_that_goes_off_while_the_gadget_starts_cuts_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, answer) = bridge_whose_start_loops(tmp.path());

    Gadget::abort_start(&*bridge);

    assert_start_was_cut(&bridge, &answer);
}

#[test]
fn a_quit_cuts_a_start_that_still_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, answer) = bridge_whose_start_loops(tmp.path());

    Gadget::begin_shutdown(&*bridge);

    assert_start_was_cut(&bridge, &answer);
}

#[test]
fn a_switch_that_goes_off_before_the_instance_exists_still_cuts_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let (bridge, probe) = probed(bridge);
    *probe.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
}

#[test]
fn a_cut_after_the_starts_last_guest_call_undoes_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), Gadget::abort_start);

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(
        guest_disables(&collector),
        0,
        "the cut stopped the store, so the guest's disable cannot run"
    );
}

/// A cut that stopped the instance while the guest's `start` ran ends
/// the start before the gadget describes itself.
#[test]
fn a_cut_during_the_guests_start_ends_the_start_before_the_describe() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.after_guest_start.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    let describes = collector
        .records()
        .iter()
        .filter(|record| record.target == "gadget.describe")
        .count();
    assert_eq!(describes, 0, "the gadget described itself after the cut");
    assert_start_undone(&bridge);
    assert_eq!(guest_disables(&collector), 0);
}

#[test]
fn a_gadget_whose_start_was_cut_late_starts_on_a_new_instance() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let cut: Arc<Mutex<Option<Arc<WasmGadgetInstance>>>> = Arc::default();
    let kept = Arc::clone(&cut);
    let cuts_the_first_start = AtomicBool::new(true);
    let (bridge, _collector) = bridge_whose_start_ends_with(tmp.path(), move |bridge| {
        if cuts_the_first_start.swap(false, Ordering::SeqCst) {
            *kept.lock().expect("not poisoned") = bridge.current_instance();
            Gadget::abort_start(bridge);
        }
    });
    torchsnap_base::best_effort::discard(
        Gadget::enable(&bridge),
        "the next start is what the test looks at",
    );

    Gadget::enable(&bridge).expect("the next start runs");

    let cut = cut
        .lock()
        .expect("not poisoned")
        .clone()
        .expect("the first start had an instance");
    let running = bridge.current_instance().expect("the gadget runs");
    assert!(
        !Arc::ptr_eq(&running, &cut),
        "the gadget runs on the instance the cut stopped"
    );
    assert!(!running.is_aborted());
    bridge.disable();
}

#[test]
fn a_late_cut_after_the_instance_already_left_answers_the_error_without_an_undo() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), |bridge| {
        // A crash or a disable took the instance first.
        drop(bridge.take_instance());
        Gadget::abort_start(bridge);
    });

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(guest_disables(&collector), 0);
}

#[test]
fn a_gadget_that_is_not_starting_ignores_an_abort() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("minimal-gadget", tmp.path());

    Gadget::abort_start(&bridge);
    Gadget::disable(&bridge);
    Gadget::enable(&bridge).expect("an abort of no start leaves the next one alone");

    assert!(bridge.instance_is_some());
}

#[test]
fn a_cut_that_lands_while_the_instance_is_built_ends_the_start() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    let cut = Arc::clone(&bridge.slot.abort_requested);
    *probe.instantiating.lock().expect("not poisoned") =
        Some(Box::new(move || cut.store(true, Ordering::SeqCst)));

    let error = Gadget::enable(&bridge).expect_err("the start was cut");

    assert!(
        format!("{error:#}").contains("turned off while it started"),
        "{error:#}"
    );
    assert_start_undone(&bridge);
    assert_eq!(
        guest_disables(&collector),
        0,
        "the guest never started, so it has nothing to disable"
    );
}

#[test]
fn a_start_whose_instance_left_the_slot_meanwhile_opens_no_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _collector) = test_bridge_collecting("minimal-gadget", tmp.path());
    let (bridge, probe) = probed(bridge);
    *probe.after_guest_start.lock().expect("not poisoned") = Some(Box::new(|bridge| {
        drop(bridge.take_instance());
    }));

    torchsnap_base::best_effort::discard(
        Gadget::enable(&bridge),
        "the start's outcome is not what the test looks at, the empty slot is",
    );

    assert_start_undone(&bridge);
}
