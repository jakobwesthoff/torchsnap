// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stats, settings actions and setting changes.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_ui::Effect;

/// The warnings the console holds about effects.
fn effect_warnings(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| {
            record.level == torchsnap_base::console::Level::Warn && record.target == "gadget.effect"
        })
        .map(|record| record.message.clone())
        .collect()
}

// =========================================================
// Stats, settings actions and setting changes
// =========================================================

#[test]
fn a_stats_item_answers_the_rows_of_the_gadget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let tree = Gadget::stats(&bridge, "log").expect("the log answers");

    assert_eq!(
        crate::test_trees::stat_facts(&tree),
        [("0".to_owned(), "setting theme=\"dark\"".to_owned())]
    );
}

#[test]
fn a_stats_item_the_gadget_does_not_know_is_an_error_with_its_text() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let error = Gadget::stats(&bridge, "nope").expect_err("the item is unknown");

    assert!(
        format!("{error:#}").starts_with("Could not read the statistics: "),
        "{error:#}"
    );
}

#[test]
fn stats_of_a_gadget_that_is_off_is_an_error() {
    let bridge = test_bridge("async-gadget").expect("bridge");

    let error = Gadget::stats(&bridge, "log").expect_err("nothing runs");

    assert_eq!(format!("{error:#}"), "The gadget is not running");
}

#[test]
fn a_settings_action_that_shows_a_message_answers_with_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let outcome = Gadget::settings_action(&bridge, "fails", None).expect("the action runs");

    assert_eq!(
        outcome.effects,
        [Effect::Fail("the action failed".to_owned())]
    );
}

#[test]
fn a_settings_action_without_a_message_reports_nothing_and_alone_in_its_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let outcome = Gadget::settings_action(&bridge, "quiet", None).expect("the action runs");

    assert!(outcome.effects.is_empty(), "{:?}", outcome.effects);
    assert_eq!(log_after_idle(&bridge), vec!["settings action quiet"]);
}

#[test]
fn a_setting_change_reaches_the_gadget_as_an_event_of_its_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));

    assert_eq!(log_after_idle(&bridge), vec!["setting theme=\"dark\""]);
}

#[test]
fn a_settings_action_hands_all_its_effects_to_the_host_under_its_call() {
    let message = |text: &str| Effect::Fail(text.to_owned());
    for (item, effects) in [
        (
            "problem",
            vec![Effect::ReportProblem("it broke".to_owned())],
        ),
        ("clear-problem", vec![Effect::ClearProblem]),
        ("refresh", vec![Effect::RerunQuery]),
        ("dismiss", vec![Effect::Dismiss]),
        (
            "two-messages",
            vec![message("first failure"), message("second failure")],
        ),
        (
            "blank",
            vec![message("The gadget did not say what went wrong")],
        ),
    ] {
        let (context, collector) = collecting_console();
        let (bridge, receiver) = requests_bridge("requests-gadget", context);

        let outcome = Gadget::settings_action(&bridge, item, None).expect("the action runs");

        assert_eq!(outcome.effects, effects, "{item}");
        assert!(outcome.op.is_some(), "{item}");
        // The host ends a call the user started, so nothing
        // of it is carried out or dropped here.
        assert!(receiver.try_recv().is_err(), "{item}");
        assert_eq!(effect_warnings(&collector), Vec::<String>::new(), "{item}");
    }
}

#[test]
fn stats_wait_behind_the_setting_change_queued_before_them() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());
    let bridge = Arc::new(bridge);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    // The lane starts nothing while the change and the stats call are
    // queued, so a stats call that skips the queue answers before the
    // change.
    lane.hold();
    Gadget::setting_changed(&*bridge, "volume", serde_json::json!(7));

    let asking = Arc::clone(&bridge);
    let stats = std::thread::spawn(move || Gadget::stats(&*asking, "log"));
    lane.wait_pending(2);
    lane.open();

    let rows = stats
        .join()
        .expect("the stats thread ends")
        .expect("the fixture answers stats");
    assert_eq!(crate::test_trees::stat_values(&rows), ["setting volume=7"]);
}

#[test]
fn a_stats_item_answers_the_facts_of_the_tree() {
    let bridge = enabled_bridge("query-only-gadget");

    let tree = Gadget::stats(&bridge, "facts").expect("a valid tree");

    assert_eq!(
        crate::test_trees::stat_facts(&tree),
        [("Count".to_owned(), "3".to_owned())]
    );
}

#[test]
fn a_settings_action_that_fails_says_that_the_action_did_not_run() {
    let bridge = enabled_bridge("lifecycle-only-gadget");

    let error = Gadget::settings_action(&bridge, "refresh", None)
        .expect_err("the component takes no events");

    assert!(
        format!("{error:#}").starts_with("Could not run the action: the gadget does not export "),
        "{error:#}"
    );
}

#[test]
fn a_failed_lane_call_reads_as_a_sentence_for_the_user() {
    let bridge = test_bridge("minimal-gadget").expect("bridge");
    let read = |error: LaneError| bridge.lane_failure("run the action", error).to_string();

    assert_eq!(
        read(LaneError::Failed("the index is gone".into())),
        "Could not run the action: the index is gone"
    );
    assert_eq!(read(LaneError::Closed), "The gadget was turned off");
    // A call that waited behind the one that crashed the instance.
    bridge.slot.crashed.store(true, Ordering::Relaxed);
    assert_eq!(read(LaneError::Closed), "The gadget stopped working");
    assert_eq!(
        read(LaneError::NotStarted),
        "The gadget did not answer in time"
    );
    assert_eq!(
        read(LaneError::NoAnswer),
        "The gadget is still working on it"
    );
    assert_eq!(
        read(LaneError::Panicked),
        "Could not run the action: the gadget's call failed in the host"
    );

    assert_eq!(
        read(LaneError::Failed("wasm trap".into())),
        "The gadget stopped working: wasm trap"
    );
}

#[test]
fn a_settings_action_on_a_gadget_that_is_off_is_an_error() {
    let bridge = test_bridge("minimal-gadget").expect("bridge");

    let error = Gadget::settings_action(&bridge, "refresh", None).expect_err("the gadget is off");

    assert_eq!(error.to_string(), "The gadget is not running");
}
