// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::lifecycle::quit::{QUIT_TIMEOUT, disable_slots, disable_slots_within};
use crate::lifecycle::{GadgetSlot, SlotChange};
use crate::test_support::recording_gadget::GATE_TIMEOUT;
use crate::test_support::recording_gadget::{
    Fixture, RecordingGadget, fixture, fixture_logging_to, setting, wait_until,
};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc as std_mpsc;
use torchsnap_base::console::Collector;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn quit_waits_for_an_enable_in_flight_and_then_disables() {
    let (gadget, control) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, false);

    let enabler = f.submit_on_thread(SlotChange::Enabled, json!(true));
    control.wait_until_started();
    let slot = Arc::clone(&f.slot);
    let (quit_done, quit_finished) = std_mpsc::channel();
    let quitter = std::thread::spawn(move || {
        disable_slots(std::slice::from_ref(&*slot));
        quit_done.send(()).expect("the test waits for the quit");
    });
    // The quit has begun once the slot takes no more changes; it
    // then waits for the lifecycle lock the enable holds.
    wait_until("the quit begins", || {
        f.slot.shutting_down.load(Ordering::SeqCst)
    });
    assert!(
        quit_finished.try_recv().is_err(),
        "the quit waits for the enable in flight"
    );
    control.release();
    quit_finished
        .recv_timeout(GATE_TIMEOUT)
        .expect("the quit did not finish within 10 s");
    enabler.join().expect("the enabler finishes");
    quitter.join().expect("the quit finishes");

    assert_eq!(
        f.events(),
        ["enable-start", "enable-end", "disable-start", "disable-end"]
    );
    assert_eq!(f.max_in_flight(), 1);
}

#[test]
fn nothing_starts_after_quit() {
    let f = fixture(RecordingGadget::default(), false);

    disable_slots(std::slice::from_ref(&*f.slot));
    f.slot.submit(SlotChange::Enabled, json!(true));
    f.slot.start();

    assert_eq!(f.enables(), 0);
}

#[test]
fn quit_before_the_start_ran_calls_no_disable() {
    let f = fixture(RecordingGadget::default(), true);

    disable_slots(std::slice::from_ref(&*f.slot));
    f.slot.start();

    assert_eq!(f.disables(), 0);
    assert_eq!(f.enables(), 0);
}

#[test]
fn quit_begins_every_shutdown_before_any_gadget_is_disabled_under_one_deadline() {
    let first = fixture(RecordingGadget::default(), true).already_running();
    let second = fixture(
        RecordingGadget {
            id: gid("second"),
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    let (one, two) = (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
    let slots: Vec<GadgetSlot> = [first, second]
        .into_iter()
        .map(|fixture| {
            Arc::try_unwrap(fixture.slot)
                .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
        })
        .collect();

    disable_slots(&slots);

    let (a, b) = (one.teardown_calls(), two.teardown_calls());
    let names = |calls: &[(&'static str, usize)]| calls.iter().map(|c| c.0).collect::<Vec<_>>();
    assert_eq!(names(&a), ["begin_shutdown", "disable_by"]);
    assert_eq!(names(&b), ["begin_shutdown", "disable_by"]);
    let (da, db) = (
        one.deadline
            .lock()
            .expect("not poisoned")
            .expect("a deadline"),
        two.deadline
            .lock()
            .expect("not poisoned")
            .expect("a deadline"),
    );
    assert_eq!(da, db, "one shared deadline");
    let latest_begin = a[0].1.max(b[0].1);
    let earliest_disable = a[1].1.min(b[1].1);
    assert!(
        latest_begin < earliest_disable,
        "every shutdown begins before the first disable: {a:?} {b:?}"
    );
}

/// Slots for `count` running gadgets that do not stop until they are cut.
fn stuck_slots(count: usize) -> (Vec<GadgetSlot>, Vec<Arc<RecordingGadget>>) {
    let fixtures: Vec<Fixture> = (0..count)
        .map(|_| fixture(RecordingGadget::default().stuck_until_cut(), true).already_running())
        .collect();
    let gadgets = fixtures.iter().map(|f| Arc::clone(&f.gadget)).collect();
    let slots = fixtures
        .into_iter()
        .map(|f| {
            Arc::try_unwrap(f.slot)
                .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
        })
        .collect();
    (slots, gadgets)
}

#[test]
fn quit_cuts_every_stuck_gadget_at_the_deadline_without_waiting_for_the_others() {
    let (slots, gadgets) = stuck_slots(3);

    disable_slots_within(&slots, std::time::Duration::from_millis(20));

    for gadget in &gadgets {
        assert!(
            gadget.ended_cut.load(Ordering::SeqCst),
            "the cut came before the wait of this gadget ended"
        );
        let deadline = gadget
            .deadline
            .lock()
            .expect("not poisoned")
            .expect("a deadline");
        let cuts = gadget.cut_times();
        assert_eq!(cuts.len(), 1, "one cut per gadget");
        assert!(cuts[0] >= deadline, "no cut before the deadline");
    }
}

/// The quit disables the gadgets side by side under its one deadline, so
/// it lasts as long as the slowest gadget and not as long as all of them
/// one after another.
#[test]
fn quit_disables_the_gadgets_side_by_side() {
    const EACH: std::time::Duration = std::time::Duration::from_millis(300);
    let fixtures: Vec<Fixture> = (0..4)
        .map(|index| {
            fixture(
                RecordingGadget {
                    id: gid(&format!("slow-{index}")),
                    ..RecordingGadget::default().disabling_for(EACH)
                },
                true,
            )
            .already_running()
        })
        .collect();
    let gadgets: Vec<_> = fixtures.iter().map(|f| Arc::clone(&f.gadget)).collect();
    let slots = owned_slots(fixtures);
    let started = std::time::Instant::now();

    disable_slots(&slots);

    let elapsed = started.elapsed();
    assert!(
        gadgets
            .iter()
            .all(|gadget| gadget.disables.load(Ordering::SeqCst) == 1),
        "every gadget is disabled"
    );
    assert!(
        elapsed < EACH * 3,
        "four disables of {EACH:?} took {elapsed:?}: they ran one after another"
    );
}

/// A gadget gets one promise for saving and cleaning up, whether it is
/// turned off or the app quits.
#[test]
fn the_quit_waits_as_long_as_a_gadget_may_take_to_tear_down() {
    assert_eq!(
        QUIT_TIMEOUT,
        torchsnap_gadget_runtime::runtime::limits::TEARDOWN_LIMIT
    );
}

#[test]
fn quit_cuts_nothing_when_every_gadget_stops_before_the_deadline() {
    let first = fixture(RecordingGadget::default(), true).already_running();
    let second = fixture(
        RecordingGadget {
            id: gid("second"),
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    let gadgets = [Arc::clone(&first.gadget), Arc::clone(&second.gadget)];
    let slots: Vec<GadgetSlot> = [first, second]
        .into_iter()
        .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
        .collect();
    let (done, finished) = std_mpsc::channel();

    let quitter = std::thread::spawn(move || {
        disable_slots_within(&slots, std::time::Duration::from_secs(60));
        done.send(()).expect("the test waits for the quit");
    });

    finished
        .recv_timeout(GATE_TIMEOUT)
        .expect("the quit does not wait for the deadline of a gadget that stopped");
    quitter.join().expect("the quit finishes");
    assert!(gadgets.iter().all(|g| g.cut_times().is_empty()));
}

#[test]
fn quit_cuts_no_gadget_that_is_off() {
    let off = fixture(RecordingGadget::default().stuck_until_cut(), false);
    let busy = fixture(
        RecordingGadget {
            id: gid("busy"),
            ..RecordingGadget::default().stuck_until_cut()
        },
        true,
    )
    .already_running();
    let gadgets = [Arc::clone(&off.gadget), Arc::clone(&busy.gadget)];
    let slots: Vec<GadgetSlot> = [off, busy]
        .into_iter()
        .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
        .collect();

    disable_slots_within(&slots, std::time::Duration::from_millis(20));

    assert_eq!(gadgets[0].cut_times().len(), 0, "off");
    assert_eq!(gadgets[1].cut_times().len(), 1, "stuck");
}

/// The slots of `fixtures`, owned, for a quit over several gadgets.
fn owned_slots(fixtures: Vec<Fixture>) -> Vec<GadgetSlot> {
    fixtures
        .into_iter()
        .map(|fixture| {
            Arc::try_unwrap(fixture.slot)
                .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
        })
        .collect()
}

/// A running gadget that panics as `gadget` says, and a running one
/// after it that does not.
fn quit_after_a_panicking_gadget(
    gadget: RecordingGadget,
) -> (Arc<RecordingGadget>, Arc<RecordingGadget>, Vec<GadgetSlot>) {
    let panicking = fixture(gadget, true).already_running();
    let next = fixture(
        RecordingGadget {
            id: gid("next"),
            ..RecordingGadget::default()
        },
        true,
    )
    .already_running();
    let (one, two) = (Arc::clone(&panicking.gadget), Arc::clone(&next.gadget));
    (one, two, owned_slots(vec![panicking, next]))
}

#[test]
fn a_panic_in_disable_leaves_the_quit_to_the_other_gadgets() {
    let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
        panic_on_disable: true,
        ..RecordingGadget::default()
    });

    disable_slots(&slots);

    assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
    assert_eq!(next.disables.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panic_in_begin_shutdown_leaves_the_quit_to_every_gadget() {
    let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
        panic_on_begin_shutdown: true,
        ..RecordingGadget::default()
    });

    disable_slots(&slots);

    let names = |gadget: &RecordingGadget| {
        gadget
            .teardown_calls()
            .iter()
            .map(|call| call.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&next), ["begin_shutdown", "disable_by"]);
    assert_eq!(names(&panicking), ["begin_shutdown", "disable_by"]);
    assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
}

#[test]
fn a_panic_during_quit_writes_one_error_about_its_gadget() {
    let collector = Collector::new(true);
    let f = fixture_logging_to(
        RecordingGadget {
            panic_on_disable: true,
            ..RecordingGadget::default()
        },
        true,
        collector.log(),
    )
    .already_running();

    disable_slots(std::slice::from_ref(&*f.slot));

    let records: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.disable")
        .collect();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
    assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
    assert!(
        records[0].message.contains("gadget bug in disable"),
        "{}",
        records[0].message
    );
}

#[test]
fn switching_a_gadget_off_leaves_its_start_running() {
    let (gadget, gate) = RecordingGadget::default().with_enable_gate();
    let f = fixture(gadget, true);
    let starting = f.start_on_thread();
    gate.wait_until_started();

    f.slot.submit(SlotChange::Enabled, json!(false));

    assert!(f.gadget.teardown_calls().is_empty(), "while enable() runs");
    assert!(f.gadget.cut_times().is_empty());
    gate.release();
    starting.join().expect("the start thread ends");
}

#[test]
fn quit_disables_a_running_gadget_once_and_skips_one_that_is_off() {
    let running = fixture(RecordingGadget::default(), true);
    running.slot.start();
    let off = fixture(RecordingGadget::default(), false);

    disable_slots(std::slice::from_ref(&*running.slot));
    disable_slots(std::slice::from_ref(&*off.slot));

    assert_eq!(running.disables(), 1);
    assert_eq!(off.disables(), 0);
}

#[test]
fn nothing_starts_after_the_quit() {
    let f = fixture(RecordingGadget::default(), true);
    f.slot.start();

    disable_slots(std::slice::from_ref(&*f.slot));
    f.slot.submit(SlotChange::Enabled, json!(true));

    assert_eq!(f.enables(), 1);
}

#[test]
fn a_gadget_panic_does_not_block_a_later_switch_or_the_quit() {
    let f = fixture(
        RecordingGadget {
            panic_on_setting: Some("boom"),
            ..RecordingGadget::default()
        },
        true,
    );
    f.slot.start();
    f.slot.submit(setting("boom"), json!(1));

    f.slot.submit(SlotChange::Enabled, json!(false));
    disable_slots(std::slice::from_ref(&*f.slot));

    assert_eq!(f.disables(), 1, "the switch still disables the gadget");
}

#[test]
fn a_crash_during_quit_changes_nothing() {
    let mut f = fixture(RecordingGadget::default(), true);
    f.slot.start();
    f.use_up_restarts();
    disable_slots(std::slice::from_ref(&*f.slot));

    f.crash("unreachable");

    assert!(f.status.crashes().is_empty());
}
