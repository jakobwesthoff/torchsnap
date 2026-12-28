// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Timers and calls asked for again.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_ui::Effect;

/// Takes the ticks that were already on their way, then expects
/// silence. A timer that still ticks never lets the receiver rest, so
/// the wait is bounded and the test fails and does not hang.
fn assert_no_more_ticks(receiver: &std::sync::mpsc::Receiver<Applied>) {
    let give_up = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while receiver
        .recv_timeout(std::time::Duration::from_millis(200))
        .is_ok()
    {
        assert!(std::time::Instant::now() < give_up, "the timer still ticks");
    }
}

// =========================================================
// Timers and calls asked for again
// =========================================================

#[test]
fn a_first_update_that_asks_to_be_called_again_gets_that_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("first-update-wakes-gadget", tmp.path()).expect("bridge");
    let (sender, receiver) = std::sync::mpsc::channel();
    Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));

    Gadget::enable(&bridge).expect("the fixture enables");

    let (_, _, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the call that the wake asked for answers its effect");
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn a_subscribed_timer_ticks_the_gadget_on_its_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());

    do_mode(&bridge, "fast-timer:50");

    let (gadget, _, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

/// A gadget's own timer must do the periodic work a manifest schedule used
/// to do: the bridge keeps the subscriptions after the call that made
/// them, with no view session open and no launcher or window anywhere in
/// the rig, and every period ticks the gadget on its lane again.
#[test]
fn a_gadget_scope_timer_keeps_ticking_with_no_view_open_and_no_launcher() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    do_mode(&bridge, "fast-timer:50");

    for round in 1..=3 {
        let (gadget, stamp, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("tick {round} arrives"));
        assert_eq!(gadget, "async-gadget");
        assert_eq!(stamp, None, "a tick has no user event behind it");
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }
    assert_eq!(lane.target().running_timers(), 1);
    let ticked = collector
        .records()
        .iter()
        .filter(|record| {
            record.target == "gadget.update" && record.threads == [timer_thread("fast")]
        })
        .count();
    assert!(ticked >= 3, "each tick is a call of its own: {ticked}");
}

#[test]
fn a_list_without_the_timer_stops_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    do_mode(&bridge, "fast-timer:50");
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");

    do_mode(&bridge, "fast-timer:0");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    assert_no_more_ticks(&receiver);
    assert_eq!(lane.target().running_timers(), 0);
}

#[test]
fn a_gadget_that_turns_off_keeps_no_timer_running() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    do_mode(&bridge, "fast-timer:50");
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("a tick arrives");
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    Gadget::disable(&bridge);

    // The lane's own check would end a timer on its next fire as well,
    // so the set itself is asked.
    assert_eq!(lane.target().running_timers(), 0);
    assert_no_more_ticks(&receiver);
}

#[test]
fn the_seventeenth_timer_of_a_gadget_is_warned_about_by_key() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);

    do_mode(&bridge, "timers:17");
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let warned = warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("t16"), "{warned:?}");
}

#[test]
fn a_search_that_asks_to_be_called_again_gets_a_call_without_a_user_event() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    assert!(
        ErasedSearch::search(&bridge, "spin", None, SearchOrder::of_a_first_search()).is_none(),
        "the gadget takes no part in the list"
    );

    assert_eq!(
        log_after_idle(&bridge),
        vec!["spun"],
        "the call the wake asked for finished the task"
    );
}
