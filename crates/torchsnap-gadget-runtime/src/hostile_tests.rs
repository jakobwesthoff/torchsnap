// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host does with the trees and calls of the `hostile-ui-gadget`
//! fixture: the rules for a tree (structure, caps, text) and for a call
//! (time, requests) hold across the wasm boundary, and none of them
//! crashes the host. The fixture is written past the SDK, whose kit
//! cleans text and cuts long lists into excerpts, so these trees and
//! calls never leave a gadget built on it.
//!
//! The caps come from `torchsnap_gadget_ui::limits`, the constants the
//! host's check reads, so a change of a cap moves the rows with it. The
//! check's own caps that are not public (depth, children, key length)
//! have unit tests in `torchsnap-gadget-ui-host`.

use super::tests::{
    FIXTURE_ROOT, Views, finishes_within_ten_seconds, item_keys, next_view_message,
    shared_compile_cache, test_caps_inner, unheard_links,
};
use super::*;
use crate::runtime::WasmRuntime;
use torchsnap_base::console::Level;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;

use crate::runtime::lane::{MAX_UNDELIVERED, NOTIFY_DELAY};
use crate::runtime::requests::{MAX_RUNNING_NETWORK_REQUESTS, MAX_WAITING_NETWORK_REQUESTS};
use torchsnap_gadget_ui::limits::{
    MAX_CATALOG_ENTRIES, MAX_IMAGE_BYTES, MAX_LIST_ITEMS, MAX_LIVE_IMAGE_BYTES, MAX_QUERY_ROWS,
    MAX_TREE_NODES,
};

type Opened = (
    torchsnap_gadget_services::host_api::views::ViewMessage,
    torchsnap_base::console::Collector,
);

/// Capabilities that let the fixture import `http`: one origin that no
/// request of these tests reaches.
fn hostile_caps(origin: &str) -> Arc<torchsnap_gadget_services::caps::ProvisionedCaps> {
    Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        http: Some(Arc::new(torchsnap_gadget_services::caps::HttpCap::new(
            vec![origin.to_owned()],
        ))),
        ..test_caps_inner()
    })
}

/// The fixture on a runtime under `limits`, enabled.
fn hostile_bridge(
    tmp: &std::path::Path,
    limits: crate::runtime::limits::GuestLimits,
    origin: &str,
) -> (Arc<WasmGadgetBridge>, torchsnap_base::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("hostile-ui-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = collecting_console();
    let compile_cache = shared_compile_cache(&source);
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::with_limits(crate::runtime::Compiler::InProcess, limits).expect("runtime"),
        unheard_links(&source, context),
        source,
        tmp,
        compile_cache,
        hostile_caps(origin),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    (Arc::new(bridge), collector)
}

fn default_hostile_bridge(
    tmp: &std::path::Path,
) -> (Arc<WasmGadgetBridge>, torchsnap_base::console::Collector) {
    hostile_bridge(tmp, Default::default(), "https://granted.test")
}

/// Opens the view `hx` with `argument` and returns its first message.
fn open_hostile(
    bridge: &WasmGadgetBridge,
    argument: &str,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    Views,
    torchsnap_gadget_services::host_api::views::ViewMessage,
) {
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(open_request(argument), sink)
        .expect("opens");
    let first = next_view_message(&mut received);
    (id, received, first)
}

fn first_of(argument: &str) -> Opened {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());
    let (_, _received, first) = open_hostile(&bridge, argument);
    (first, collector)
}

/// What an update message says: whether a tree was accepted, why one was
/// refused, and what the image store holds.
fn outcome_of(
    message: &torchsnap_gadget_services::host_api::views::ViewMessage,
) -> (bool, Option<String>) {
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update { tree, refused, .. } =
        message
    else {
        panic!("an update, got {message:?}");
    };
    (tree.is_some(), refused.clone())
}

/// Polls `condition` every 10 ms until it holds or `limit` passes, and
/// says whether it held.
fn eventually(limit: std::time::Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while !condition() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

fn gadget_records(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level >= Level::Warn)
        .map(|record| record.message.clone())
        .collect()
}

// ---- the structure of a tree -----------------------------

#[test]
fn a_tree_nested_past_the_parsers_limit_is_refused_and_the_session_stays_open() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());
    let (id, mut received, first) = open_hostile(&bridge, "deep");

    let (accepted, refused) = outcome_of(&first);
    assert!(!accepted);
    let refused = refused.expect("the refusal says why");
    assert!(
        refused.contains("recursion limit exceeded"),
        "the refusal names the limit: {refused}"
    );
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains("recursion limit exceeded")),
        "and the console has it: {:?}",
        gadget_records(&collector)
    );

    // The session is open: a message after the refusal gets its update.
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message("count".into()),
        None,
    );
    let next = next_view_message(&mut received);
    assert!(outcome_of(&next).0, "the next tree is accepted: {next:?}");
    assert!(format!("{next:?}").contains("taken=0"), "{next:?}");
}

#[test]
fn a_search_answer_nested_past_the_parsers_limit_shows_nothing_and_says_why() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());

    let answer = bridge.search("hx:deep", None, SearchOrder::of_a_first_search());

    assert!(
        !matches!(
            answer,
            Some(GadgetResponse::WithInline {
                inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Offer(
                    _
                ),
                ..
            })
        ),
        "no inline view of a tree that is too deep"
    );
    assert!(!gadget_records(&collector).is_empty());
}

// ---- the caps of a tree ----------------------------------

#[test]
fn a_tree_of_the_most_nodes_is_accepted_and_one_more_is_refused() {
    let (at, collector) = first_of(&format!("nodes:{MAX_TREE_NODES}"));
    assert_eq!(outcome_of(&at), (true, None));
    assert!(
        gadget_records(&collector).is_empty(),
        "{:?}",
        gadget_records(&collector)
    );

    let (over, _) = first_of(&format!("nodes:{}", MAX_TREE_NODES + 1));
    let (accepted, refused) = outcome_of(&over);
    assert!(!accepted);
    assert!(refused.is_some());
}

#[test]
fn a_list_of_the_most_rows_is_accepted_and_one_more_is_refused() {
    let (at, collector) = first_of(&format!("items:{MAX_LIST_ITEMS}"));
    assert_eq!(item_keys(&at).len(), MAX_LIST_ITEMS);
    assert!(
        gadget_records(&collector).is_empty(),
        "{:?}",
        gadget_records(&collector)
    );

    let (over, collector) = first_of(&format!("items:{}", MAX_LIST_ITEMS + 1));
    let (accepted, refused) = outcome_of(&over);
    assert!(
        !accepted,
        "a list sends at most {MAX_LIST_ITEMS} rows at a time"
    );
    let refused = refused.expect("the refusal says why");
    assert!(
        refused.contains(&format!(
            "{} rows, the limit is {MAX_LIST_ITEMS}",
            MAX_LIST_ITEMS + 1
        )),
        "{refused}"
    );
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains(&refused)),
        "and the console has it: {:?}",
        gadget_records(&collector)
    );
}

#[test]
fn an_image_of_the_most_bytes_is_kept_and_one_byte_more_is_not() {
    let big = torchsnap_gadget_services::host_api::views::ImageSource::Key("big".into());
    let images = |message: &torchsnap_gadget_services::host_api::views::ViewMessage| {
        let torchsnap_gadget_services::host_api::views::ViewMessage::Update { images, .. } =
            message
        else {
            panic!("an update, got {message:?}");
        };
        images.contains_key(&big)
    };

    let (at, _) = first_of(&format!("image:{MAX_IMAGE_BYTES}"));
    assert!(images(&at));

    let (over, collector) = first_of(&format!("image:{}", MAX_IMAGE_BYTES + 1));
    assert!(!images(&over));
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains("\"big\"")),
        "{:?}",
        gadget_records(&collector)
    );
}

// ---- the text of a tree ----------------------------------

/// What the host says of the fixture's text with bidirectional controls,
/// a zero-width space and a tag character: it cleans no text a gadget
/// sends, so a tree that holds one is refused.
const UNCLEAN_TEXT: &str = "the text holds control, bidi or invisible characters";

#[test]
fn a_tree_with_bidirectional_controls_and_invisible_characters_is_refused() {
    let (first, collector) = first_of("bidi");

    let (accepted, refused) = outcome_of(&first);
    assert!(!accepted, "no tree reaches the launcher: {first:?}");
    let refused = refused.expect("the refusal says why");
    assert!(refused.contains(UNCLEAN_TEXT), "{refused}");
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains(UNCLEAN_TEXT)),
        "and the console has it: {:?}",
        gadget_records(&collector)
    );
}

#[test]
fn a_search_answer_with_bidirectional_controls_is_refused_as_well() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = default_hostile_bridge(tmp.path());

    let answer = bridge.search("hx:bidi", None, SearchOrder::of_a_first_search());

    let Some(GadgetResponse::WithInline {
        inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Refused(reason),
        ..
    }) = answer
    else {
        panic!("a refused inline view, got {answer:?}");
    };
    assert!(reason.contains(UNCLEAN_TEXT), "{reason}");
}

// ---- the keys of a tree ----------------------------------

#[test]
fn two_rows_with_one_key_are_refused_and_the_host_says_why() {
    let (first, collector) = first_of("dup-keys");

    let (accepted, refused) = outcome_of(&first);
    assert!(!accepted, "the host keeps no row of the two: {first:?}");
    let refused = refused.expect("the refusal says why");
    assert!(
        refused.contains("the key \"same\" is used by an earlier sibling"),
        "{refused}"
    );
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains("earlier sibling")),
        "{:?}",
        gadget_records(&collector)
    );
}

// ---- the catalog -----------------------------------------

#[test]
fn a_catalog_over_the_cap_is_refused_and_the_gadget_is_told() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let sessions = Gadget::view_sessions(&*bridge).expect("sessions");
    let kept = || Gadget::entries(&*bridge).len();
    let mut publish = |count: usize| {
        sessions.send(
            id,
            torchsnap_gadget_services::host_api::views::UiEvent::Message(format!(
                "publish:{count}"
            )),
            None,
        );
        format!("{:?}", next_view_message(&mut received))
    };

    let within = publish(10);
    assert!(within.contains("accepted=true"), "{within}");
    assert_eq!(kept(), 10);

    // Past the cap of the list and within the cap of the tree: refused,
    // the gadget is told why and the list stays as it was.
    let over_the_list = publish(MAX_CATALOG_ENTRIES + 1);
    assert!(over_the_list.contains("accepted=false"), "{over_the_list}");
    let expected = format!(
        "{} rows, the limit is {MAX_CATALOG_ENTRIES}",
        MAX_CATALOG_ENTRIES + 1
    );
    assert!(over_the_list.contains(&expected), "{over_the_list}");
    assert_eq!(kept(), 10, "the refused list leaves the list as it was");
    assert!(
        collector
            .records()
            .iter()
            .any(|record| record.target == "gadget.catalog"
                && record.level == Level::Warn
                && record.message.contains("refused the catalog tree")),
        "the refusal is on the console: {:?}",
        gadget_records(&collector)
    );

    // Past the cap of the tree: refused as well.
    let over_the_tree = publish(2 * MAX_CATALOG_ENTRIES + 48);
    assert!(over_the_tree.contains("accepted=false"), "{over_the_tree}");
    assert!(over_the_tree.contains("the limit is"), "{over_the_tree}");
    assert_eq!(kept(), 10, "the refused tree leaves the list as it was");
}

#[test]
fn a_full_catalog_of_ordinary_rows_is_published() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let sessions = Gadget::view_sessions(&*bridge).expect("sessions");

    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message(format!(
            "publish-ordinary:{MAX_CATALOG_ENTRIES}"
        )),
        None,
    );
    let said = format!("{:?}", next_view_message(&mut received));

    assert!(said.contains("accepted=true"), "{said}");
    assert_eq!(Gadget::entries(&*bridge).len(), MAX_CATALOG_ENTRIES);
}

#[test]
fn a_full_answer_of_ordinary_rows_is_taken() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());

    let answer = bridge.search(
        &format!("hx:rows:{MAX_QUERY_ROWS}"),
        None,
        SearchOrder::of_a_first_search(),
    );

    let Some(GadgetResponse::Results(rows)) = answer else {
        panic!("rows, got {:?}", gadget_records(&collector));
    };
    assert_eq!(rows.len(), MAX_QUERY_ROWS);
}

// ---- the time and the requests of a call -----------------

/// Limits that cut a call at 400 ms and give a teardown call 200 ms.
fn short_limits() -> crate::runtime::limits::GuestLimits {
    crate::runtime::limits::GuestLimits {
        quick: std::time::Duration::from_millis(400),
        long: std::time::Duration::from_millis(400),
        quick_slow: std::time::Duration::from_millis(100),
        long_slow: std::time::Duration::from_millis(100),
        teardown: std::time::Duration::from_millis(200),
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    }
}

#[test]
fn a_view_update_that_loops_is_cut_and_the_gadget_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = hostile_bridge(tmp.path(), short_limits(), "https://granted.test");
    let (id, _received, _) = open_hostile(&bridge, "nodes:3");
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message("loop".into()),
        None,
    );

    assert!(
        lane.wait_idle(std::time::Duration::from_secs(10)),
        "the loop ended"
    );
    assert!(
        collector.records().iter().any(|record| record
            .message
            .contains("ran longer than its time limit of 400 ms")),
        "{:?}",
        gadget_records(&collector)
    );
    assert!(
        !bridge.instance_is_some(),
        "the gadget is turned off, not left running"
    );
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());
}

// A user who turns the gadget off while its view loops waits for the idle
// grace and the teardown call, not for the loop.
#[test]
fn turning_the_gadget_off_while_its_view_loops_returns_near_the_teardown_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    // The call limits stay at their defaults, so only the turn-off ends the
    // loop.
    let teardown = std::time::Duration::from_millis(200);
    let limits = crate::runtime::limits::GuestLimits {
        teardown,
        tick: std::time::Duration::from_millis(5),
        ..Default::default()
    };
    let (bridge, _) = hostile_bridge(tmp.path(), limits, "https://granted.test");
    // The idle grace scaled down from the app's 3 s: what the test shows is
    // that the turn-off does not wait for the loop, which holds for any
    // grace far below the loop's call limit.
    let bridge = Arc::new(
        Arc::try_unwrap(bridge)
            .unwrap_or_else(|_| panic!("the bridge has one owner"))
            .with_teardown_times(
                std::time::Duration::from_millis(300),
                std::time::Duration::from_secs(1),
            ),
    );
    let (id, _received, _) = open_hostile(&bridge, "nodes:3");
    let lane = bridge.lane().expect("lane");
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message("loop".into()),
        None,
    );
    assert!(
        eventually(std::time::Duration::from_secs(5), || !lane
            .wait_idle(std::time::Duration::ZERO)),
        "the loop started"
    );

    let started = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    let waited = started.elapsed();
    let most = bridge.teardown_times.idle_wait + teardown + std::time::Duration::from_secs(1);
    assert!(waited < most, "disable took {waited:?}, not under {most:?}");
    assert!(!bridge.instance_is_some());
}

#[test]
fn a_gadget_that_notifies_its_view_two_hundred_times_is_held_to_a_queue_and_told_by_the_log() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let sessions = Gadget::view_sessions(&*bridge).expect("sessions");
    let dropped = || {
        gadget_records(&collector)
            .iter()
            .filter(|record| record.contains("Dropped a notify"))
            .count()
    };

    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message("storm".into()),
        None,
    );
    // The host says so for each notify it dropped, in the storm's call.
    assert!(
        eventually(std::time::Duration::from_secs(10), || dropped()
            >= 200 - MAX_UNDELIVERED),
        "{} records of {}",
        dropped(),
        200 - MAX_UNDELIVERED
    );

    // The notifies of a UI call are held while views run and for
    // `NOTIFY_DELAY` after, and a view call made meanwhile starts the hold
    // over. So the count is asked for at intervals longer than the hold,
    // until the view took what the session held.
    let mut taken_by_now = || -> usize {
        sessions.send(
            id,
            torchsnap_gadget_services::host_api::views::UiEvent::Message("count".into()),
            None,
        );
        let mut shown = String::new();
        while !shown.contains("taken=") {
            shown = format!("{:?}", next_view_message(&mut received));
        }
        shown
            .split("taken=")
            .nth(1)
            .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|digits| digits.parse().ok())
            .expect("a count")
    };
    let mut taken = taken_by_now();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while taken < MAX_UNDELIVERED && std::time::Instant::now() < deadline {
        std::thread::sleep(NOTIFY_DELAY * 2);
        taken = taken_by_now();
    }

    assert_eq!(
        taken, MAX_UNDELIVERED,
        "a session holds {MAX_UNDELIVERED} undelivered messages, the rest of the 200 notifies are dropped"
    );
    assert_eq!(
        dropped(),
        200 - MAX_UNDELIVERED,
        "one record for each dropped notify"
    );
}

#[test]
fn requests_from_a_view_update_start_up_to_the_cap_and_refuse_the_rest() {
    let server = httpmock::MockServer::start();
    let never = server.mock(|when, then| {
        when.any_request();
        then.status(200).delay(std::time::Duration::from_secs(30));
    });
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = hostile_bridge(tmp.path(), Default::default(), &server.base_url());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let allowed = MAX_RUNNING_NETWORK_REQUESTS + MAX_WAITING_NETWORK_REQUESTS;

    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message(format!(
            "http:{}:{}",
            server.url("/slow"),
            allowed + 4
        )),
        None,
    );

    // The call that answers is the one the update ran in.
    let answered = format!("{:?}", next_view_message(&mut received));
    assert!(
        answered.contains(&format!("started={allowed} refused=4")),
        "{answered}"
    );
    assert!(answered.contains("Busy"), "{answered}");
    assert_the_requests_end_with_the_turn_off(&bridge, &never, true);
}

/// The requests of `server` run at most `MAX_RUNNING_NETWORK_REQUESTS` at once,
/// and the turn-off returns within its limit and ends them all.
/// `watch_after` also waits half a second to see that none of the waiting
/// requests starts once a running one ended. Which call started the
/// requests does not change what the turn-off does to them, so one of the
/// tests that share this helper watches.
fn assert_the_requests_end_with_the_turn_off(
    bridge: &Arc<WasmGadgetBridge>,
    never: &httpmock::Mock<'_>,
    watch_after: bool,
) {
    assert!(
        eventually(std::time::Duration::from_secs(10), || never.calls()
            == MAX_RUNNING_NETWORK_REQUESTS),
        "{} requests reached the server",
        never.calls()
    );

    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(bridge);
    finishes_within_ten_seconds(move || turning_off.disable());
    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        disabling.elapsed()
    );

    if !watch_after {
        return;
    }
    // A request that was cancelled frees its slot for no other.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(
        never.calls(),
        MAX_RUNNING_NETWORK_REQUESTS,
        "a waiting request started after the turn-off"
    );
}

#[test]
fn requests_from_a_gadget_update_start_up_to_the_cap_and_refuse_the_rest() {
    let server = httpmock::MockServer::start();
    let never = server.mock(|when, then| {
        when.any_request();
        then.status(200).delay(std::time::Duration::from_secs(30));
    });
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = hostile_bridge(tmp.path(), Default::default(), &server.base_url());
    let allowed = MAX_RUNNING_NETWORK_REQUESTS + MAX_WAITING_NETWORK_REQUESTS;

    // The gadget's own `update` answers an action by starting the requests,
    // and says what became of them in the error it returns.
    let refused = bridge
        .execute(
            &format!("http:{}:{}", server.url("/slow"), allowed + 4),
            None,
        )
        .expect_err("the fixture reports the count as an error");

    let said = format!("{refused:#}");
    assert!(
        said.contains(&format!("started={allowed} refused=4")),
        "{said}"
    );
    assert!(said.contains("Busy"), "{said}");
    assert_the_requests_end_with_the_turn_off(&bridge, &never, false);
}

// ---- the images of a view --------------------------------

#[test]
fn the_images_a_view_keeps_live_stay_within_the_budget() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    // One image more than the budget holds, each of the most bytes one may
    // have.
    let fit = (MAX_LIVE_IMAGE_BYTES / MAX_IMAGE_BYTES) as usize;

    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Message(format!(
            "images:{}:{MAX_IMAGE_BYTES}",
            fit + 1
        )),
        None,
    );

    let message = next_view_message(&mut received);
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update { images, .. } = &message
    else {
        panic!("an update, got {message:?}");
    };
    let held: u64 = images
        .values()
        .filter_map(|picture| picture.held())
        .map(|bytes| bytes.len() as u64)
        .sum();
    assert!(held <= MAX_LIVE_IMAGE_BYTES, "{held} bytes are held");
    assert_eq!(images.len(), fit, "the image past the budget is not kept");
}

/// The request to open the view `hx` with `argument`.
fn open_request(argument: &str) -> torchsnap_gadget_services::host_api::views::OpenView {
    torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: "hx".into(),
        argument: Some(argument.into()),
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}
