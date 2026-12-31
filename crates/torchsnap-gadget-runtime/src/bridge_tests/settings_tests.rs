// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stats, settings actions and setting changes.

use super::super::*;
use super::support::*;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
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
        format!("{error:#}").contains("gadget stats() returned error"),
        "{error:#}"
    );
}

#[test]
fn stats_of_a_gadget_that_is_off_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("async-gadget", tmp.path()).expect("bridge");

    let error = Gadget::stats(&bridge, "log").expect_err("nothing runs");

    assert!(
        format!("{error:#}").contains("disabled gadget"),
        "{error:#}"
    );
}

#[test]
fn a_settings_action_that_shows_a_message_reports_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let reply = Gadget::settings_action(&bridge, "fails", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("the action failed"));
}

#[test]
fn a_settings_action_without_a_message_reports_nothing_and_alone_in_its_call() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _receiver) = async_bridge(tmp.path());

    let reply = Gadget::settings_action(&bridge, "quiet", None).expect("the action runs");

    assert_eq!(reply.message, None);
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
fn a_settings_action_that_reports_a_problem_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    let reply = Gadget::settings_action(&bridge, "problem", None).expect("the action runs");

    assert_eq!(reply.message, None, "a problem is no failure of the action");
    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the problem reaches the host");
    assert_eq!(gadget, "requests-gadget");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::ReportProblem("it broke".to_owned())]);
}

#[test]
fn a_settings_action_that_clears_a_problem_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    let reply = Gadget::settings_action(&bridge, "clear-problem", None).expect("the action runs");

    assert_eq!(reply.message, None);
    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the clearing reaches the host");
    assert_eq!(gadget, "requests-gadget");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::ClearProblem]);
}

#[test]
fn a_settings_action_that_asks_to_search_again_hands_it_to_the_host() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), quiet_console());

    Gadget::settings_action(&bridge, "refresh", None).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh reaches the host");
    assert_eq!(applied, None);
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn a_settings_action_drops_an_effect_it_has_no_use_for_and_warns_once_by_kind() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), context);

    let reply = Gadget::settings_action(&bridge, "dismiss", None).expect("the action runs");

    assert_eq!(reply.message, None);
    assert!(receiver.try_recv().is_err(), "a dismiss reaches nobody");
    let warned = effect_warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("dismiss"), "{warned:?}");
}

#[test]
fn a_second_message_of_a_settings_action_is_dropped_with_a_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = requests_bridge("requests-gadget", tmp.path(), context);

    let reply = Gadget::settings_action(&bridge, "two-messages", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("first failure"));
    let warned = effect_warnings(&collector);
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("show-message"), "{warned:?}");
}

#[test]
fn a_blank_message_of_a_settings_action_is_still_a_failure() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let reply = Gadget::settings_action(&bridge, "blank", None).expect("the action runs");

    assert_eq!(reply.message.as_deref(), Some("The settings action failed"));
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
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("query-only-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "facts").expect("a valid tree");

    assert_eq!(
        crate::test_trees::stat_facts(&tree),
        [("Count".to_owned(), "3".to_owned())]
    );
}

#[test]
fn a_failed_lane_call_reads_as_the_text_its_caller_can_use() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
    let read = |error: LaneError| bridge.lane_failure("search", error).to_string();

    assert_eq!(
        read(LaneError::Failed("the index is gone".into())),
        "gadget search() returned error: the index is gone"
    );
    assert_eq!(read(LaneError::Closed), "the gadget was turned off");
    // A call that waited behind the one that crashed the instance.
    bridge.slot.crashed.store(true, Ordering::Relaxed);
    assert_eq!(read(LaneError::Closed), "the gadget stopped");
    assert_eq!(
        read(LaneError::NotStarted),
        "the gadget did not answer in time"
    );
    assert_eq!(
        read(LaneError::NoAnswer),
        "the gadget is still working on it"
    );
    assert_eq!(
        read(LaneError::Panicked),
        "the gadget's call failed in the host"
    );

    // A call that crashed the gadget has its one line as the text.
    bridge.slot.crashed.store(true, Ordering::Relaxed);
    assert_eq!(read(LaneError::Failed("wasm trap".into())), "wasm trap");
}

#[test]
fn a_settings_action_on_a_gadget_that_is_off_is_an_error() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

    let error = Gadget::settings_action(&bridge, "refresh", None).expect_err("the gadget is off");

    assert_eq!(
        error.to_string(),
        "settings_action() called on disabled gadget"
    );
}
