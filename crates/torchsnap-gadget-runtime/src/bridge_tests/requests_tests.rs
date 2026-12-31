// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Requests a gadget starts.

use super::super::*;
use super::support::*;
use crate::runtime::lane::Queued;
use torchsnap_base::console::testing::{collecting_console, quiet_console};
use torchsnap_gadget_services::host_api::clipboard::ClipContent;
use torchsnap_gadget_ui::Effect;

/// The fixture whose finished fetch and whose timer each write to the
/// clipboard, with the writes the host let through.
fn writing_bridge(
    dir: &std::path::Path,
) -> (
    WasmGadgetBridge,
    std::sync::mpsc::Receiver<Applied>,
    std::sync::mpsc::Receiver<Vec<ClipContent>>,
) {
    let (sender, writes) = std::sync::mpsc::channel();
    let sender = Mutex::new(sender);
    let (bridge, receiver) = requests_bridge_with_clipboard(
        "sdk-requests-gadget",
        dir,
        quiet_console(),
        move |contents| {
            torchsnap_base::best_effort::discard(
                sender.lock().expect("not poisoned").send(contents),
                "the test may be over",
            );
        },
    );
    (bridge, receiver, writes)
}

// A call may start a request only in the exports made for the gadget's
// own work. The fixture tries from `describe` and from `stats` and
// records what the host answered.

const REFUSED_START: &str = "not-in-call";

/// The text of the field `key` of a console record, `None` when it has none.
fn text_field(record: &torchsnap_base::console::Record, key: &str) -> Option<String> {
    record.fields.iter().find_map(|(name, value)| match value {
        torchsnap_base::console::Value::Text(text) if name == key => Some(text.clone()),
        _ => None,
    })
}

/// The `gadget.update` records of a collector, oldest first.
fn update_records(
    collector: &torchsnap_base::console::Collector,
) -> Vec<Arc<torchsnap_base::console::Record>> {
    collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.update")
        .collect()
}

/// The record of the update that took the action `command`.
fn update_taking(
    collector: &torchsnap_base::console::Collector,
    command: &str,
) -> Arc<torchsnap_base::console::Record> {
    let needle = format!("action {command}");
    update_records(collector)
        .into_iter()
        .find(|record| text_field(record, "events").is_some_and(|text| text.contains(&needle)))
        .expect("the update that took the action wrote its record")
}

fn async_action(mode: &str) -> Queued {
    act(&serde_json::json!({ "Do": mode }).to_string())
}

// =========================================================
// Requests, their stamps and their threads
// =========================================================

#[test]
fn a_finished_request_reaches_the_gadget_and_its_refresh_reaches_the_sink() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());

    bridge
        .lane()
        .expect("an enabled gadget has a lane")
        .enqueue(sleep_refresh(None));

    let (gadget, stamp, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh of the finished task arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(stamp, None);
    assert_eq!(effects, vec![Effect::RerunQuery]);
}

#[test]
fn a_request_started_in_enable_completes_on_the_lane() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let store = torchsnap_base::settings::memory::MemorySettings::with_keys(&[
        "gadgets.async-gadget.nap-at-start",
    ]);
    let settings = torchsnap_base::settings::GadgetSettings::new(
        Arc::new(store),
        &torchsnap_gadget_manifest::test_support::gid("async-gadget"),
    );
    let (_bridge, receiver) = async_bridge_with_settings(
        tmp.path(),
        quiet_console(),
        |_| {},
        Some(Arc::new(settings)),
    );

    // The first asks for what the boot task wants, with the first update.
    for arrives in ["the boot task", "the request started in enable"] {
        let (_, _, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("the refresh of {arrives} arrives"));
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }
}

#[test]
fn a_stamped_shortcut_lends_its_stamp_to_the_request_it_starts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("sdk-requests-gadget", tmp.path(), quiet_console());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 9,
        user_event_at: std::time::Instant::now(),
    };

    Gadget::handle_shortcut(&bridge, "ping", Some(stamp)).expect("the shortcut runs");

    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(gadget, "sdk-requests-gadget");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

#[test]
fn a_stamped_settings_action_lends_its_stamp_to_the_request_it_starts() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = requests_bridge("sdk-requests-gadget", tmp.path(), quiet_console());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 9,
        user_event_at: std::time::Instant::now(),
    };

    Gadget::settings_action(&bridge, "fetch", Some(stamp)).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

#[test]
fn the_result_of_a_request_may_write_to_the_clipboard_for_the_shortcut_that_started_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver, writes) = writing_bridge(tmp.path());

    let stamp = crate::runtime::host::test_support::stamp_aged(std::time::Duration::ZERO);
    Gadget::handle_shortcut(&bridge, "ping", Some(stamp)).expect("the shortcut runs");

    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the finished request is handled");
    assert_eq!(
        writes.try_recv(),
        Ok(vec![ClipContent::Text("fetched".to_owned())])
    );
}

#[test]
fn a_timer_a_user_action_started_may_not_write_to_the_clipboard() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver, writes) = writing_bridge(tmp.path());

    let stamp = crate::runtime::host::test_support::stamp_aged(std::time::Duration::ZERO);
    Gadget::settings_action(&bridge, "timer", Some(stamp)).expect("the action runs");

    let (_, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the timer fires");
    assert_eq!(applied, None);
    assert_eq!(
        effects,
        vec![Effect::ReportProblem(
            "the clipboard write is not permitted: needs a user action".to_owned()
        )]
    );
    assert!(writes.try_recv().is_err(), "nothing reached the clipboard");
}

#[test]
fn a_stamped_action_lends_its_stamp_to_the_request_it_starts() {
    let server = httpmock::MockServer::start();
    let _page = server.mock(|when, then| {
        when.method(httpmock::Method::GET);
        then.status(200);
    });
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, receiver) = async_bridge(tmp.path());
    let stamp = torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 7,
        user_event_at: std::time::Instant::now(),
    };
    let command =
        serde_json::json!({ "Do": format!("http-dismiss:{}", server.url("/")) }).to_string();

    torchsnap_gadget_services::host_api::gadget_contract::Gadget::execute(
        &bridge,
        &command,
        Some(stamp),
    )
    .expect("the action runs");

    let (gadget, applied, effects) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the dismiss of the finished request arrives");
    assert_eq!(gadget, "async-gadget");
    assert_eq!(applied, Some(stamp));
    assert_eq!(effects, vec![Effect::Dismiss]);
}

#[test]
fn a_stats_call_may_not_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "start").expect("the fixture answers stats");

    assert_eq!(crate::test_trees::stat_values(&tree), [REFUSED_START]);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 0, "nothing was started");
}

#[test]
fn a_describe_call_may_not_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    let tree = Gadget::stats(&bridge, "log").expect("the fixture answers stats");

    assert_eq!(
        crate::test_trees::stat_values(&tree),
        [format!("describe: {REFUSED_START}")]
    );
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 0, "nothing was started");
}

#[test]
fn a_search_may_start_a_request() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("requests-gadget", tmp.path());

    Gadget::search(&bridge, "go", None, SearchOrder::of_a_first_search());

    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 1);
}

#[test]
fn a_gadget_that_uses_requests_and_no_website_metadata_enables_without_that_grant() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_bridge("sdk-requests-gadget", tmp.path());

    let lane = bridge.lane().expect("an enabled gadget has a lane");
    assert_eq!(lane.target().open_requests(), 1, "its start sleeps");
}

/// The thread `request:<n>` is how a request is found: the record of the
/// call that started it and the one that took its completion are both in it.
#[test]
fn a_request_is_in_a_thread_on_the_record_of_the_call_that_started_it_and_on_its_completion() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleep-refresh"));
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the refresh of the finished task arrives");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let started = update_taking(&collector, "{\"Do\":\"sleep-refresh\"}");
    assert_eq!(started.threads.len(), 1, "{:?}", started.threads);
    let thread = started.threads[0].clone();
    assert_eq!(text_field(&started, "requests"), None);
    let completed = update_records(&collector)
        .into_iter()
        .find(|record| {
            text_field(record, "events").is_some_and(|events| events.contains("completed"))
        })
        .expect("a later update took the completion");
    assert_eq!(completed.threads, [thread]);
    let events = text_field(&completed, "events").expect("the update lists its events");
    assert!(!events.contains('#'), "{events}");
}

#[test]
fn two_requests_started_in_one_call_are_two_threads_of_its_record_in_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleeps:2"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let record = update_taking(&collector, "{\"Do\":\"sleeps:2\"}");
    let [first, second] = record.threads.as_slice() else {
        panic!("expected two threads, got {:?}", record.threads);
    };
    let number: u64 = first.id.parse().expect("a request number");
    assert_eq!(*first, request_thread(number));
    assert_eq!(*second, request_thread(number + 1));
}

#[test]
fn a_call_that_starts_nothing_is_in_no_request_thread_after_a_call_that_did() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    let (bridge, _receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");
    lane.enqueue(async_action("sleeps:2"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let later = update_records(&collector)
        .into_iter()
        .find(|record| {
            text_field(record, "events").is_some_and(|text| text.contains("setting theme"))
        })
        .expect("the setting change wrote its record");
    assert_eq!(later.threads, []);
}

#[test]
fn with_the_console_off_a_request_starts_and_completes_and_nothing_is_written() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (context, collector) = collecting_console();
    collector.set_enabled(false);
    let (bridge, receiver) = async_bridge_in(tmp.path(), context);
    let lane = bridge.lane().expect("an enabled gadget has a lane");

    lane.enqueue(async_action("sleep-refresh"));

    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the request completes and its refresh arrives");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(collector.records().is_empty());
}
