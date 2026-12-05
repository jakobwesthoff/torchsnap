// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the host does with the trees and calls of the `hostile-ui-gadget`
//! fixture: the rules for a tree (structure, caps, text) and for a call
//! (time, requests) hold across the wasm boundary, and none of them
//! crashes the host. The fixture is written past the SDK, whose builders
//! and validator would keep these trees and calls within the rules.
//!
//! The caps come from `torchsnap_gadget_ui::limits`, the constants the
//! validator reads, so a change of a cap moves the rows with it. The
//! validator's own caps that are not public (depth, children, key length)
//! have unit tests in the model crate.

use super::tests::{
    FIXTURE_ROOT, Views, finishes_within_ten_seconds, item_keys, next_view_message, test_caps_inner,
};
use super::*;
use crate::console::Level;
use crate::wasm::logging::channel::LogContext;
use crate::wasm::runtime::WasmRuntime;
use crate::wasm::source::DirectorySource;

use torchsnap_gadget_ui::limits::{IMAGE_BYTES, LIST_ITEMS, TREE_NODES};

type Opened = (crate::views::ViewMessage, crate::console::Collector);

/// Capabilities that let the fixture import `http`: one origin that no
/// request of these tests reaches.
fn hostile_caps(origin: &str) -> Arc<crate::caps::ProvisionedCaps> {
    Arc::new(crate::caps::ProvisionedCaps {
        http: Some(Arc::new(crate::caps::HttpCap::new(vec![origin.to_owned()]))),
        ..test_caps_inner()
    })
}

/// The fixture on a runtime under `limits`, enabled.
fn hostile_bridge(
    tmp: &std::path::Path,
    limits: crate::wasm::runtime::limits::GuestLimits,
    origin: &str,
) -> (Arc<WasmGadgetBridge>, crate::console::Collector) {
    let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("hostile-ui-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> =
        Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
    let manifest = source.manifest().clone();
    let (context, collector) = LogContext::test_context_collecting();
    let bridge = WasmGadgetBridge::new(
        manifest,
        WasmRuntime::with_limits(limits).expect("runtime"),
        context,
        source,
        tmp,
        hostile_caps(origin),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    (Arc::new(bridge), collector)
}

fn default_hostile_bridge(
    tmp: &std::path::Path,
) -> (Arc<WasmGadgetBridge>, crate::console::Collector) {
    hostile_bridge(tmp, Default::default(), "https://granted.test")
}

/// Opens the view `hx` with `argument` and returns its first message.
fn open_hostile(
    bridge: &WasmGadgetBridge,
    argument: &str,
) -> (crate::views::SessionId, Views, crate::views::ViewMessage) {
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            crate::views::OpenView {
                view: "hx".into(),
                argument: Some(argument.into()),
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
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
fn outcome_of(message: &crate::views::ViewMessage) -> (bool, Option<String>) {
    let crate::views::ViewMessage::Update { tree, refused, .. } = message else {
        panic!("an update, got {message:?}");
    };
    (tree.is_some(), refused.clone())
}

fn gadget_records(collector: &crate::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        .filter(|record| record.level >= Level::Warn)
        .map(|record| record.message.clone())
        .collect()
}

// ---- the structure of a tree -----------------------------

#[test]
fn a_tree_that_is_its_own_descendant_is_refused_and_the_session_stays_open() {
    let (first, collector) = first_of("cycle");

    let (accepted, refused) = outcome_of(&first);
    assert!(!accepted);
    assert!(refused.is_some(), "the refusal says why");
    assert!(
        !gadget_records(&collector).is_empty(),
        "and the console has it"
    );
}

#[test]
fn a_node_under_two_parents_is_refused() {
    let (first, _) = first_of("two-parents");

    let (accepted, refused) = outcome_of(&first);
    assert!(!accepted);
    assert!(refused.is_some());
}

#[test]
fn a_search_answer_that_is_its_own_descendant_shows_nothing_and_says_why() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());

    let answer = bridge.search("hx:cycle", None);

    assert!(
        !matches!(
            answer,
            Some(GadgetResponse::WithInline {
                inline: crate::commands::types::InlineAnswer::Offer(_),
                ..
            })
        ),
        "no inline view of a cycle"
    );
    assert!(!gadget_records(&collector).is_empty());
}

// ---- the caps of a tree ----------------------------------

#[test]
fn a_tree_of_the_most_nodes_is_accepted_and_one_more_is_refused() {
    let (at, collector) = first_of(&format!("nodes:{TREE_NODES}"));
    assert_eq!(outcome_of(&at), (true, None));
    assert!(
        gadget_records(&collector).is_empty(),
        "{:?}",
        gadget_records(&collector)
    );

    let (over, _) = first_of(&format!("nodes:{}", TREE_NODES + 1));
    let (accepted, refused) = outcome_of(&over);
    assert!(!accepted);
    assert!(refused.is_some());
}

#[test]
fn a_collection_of_the_most_items_is_kept_whole_and_the_next_one_is_cut() {
    let item_count = |message: &crate::views::ViewMessage| item_keys(message).len();

    let (at, collector) = first_of(&format!("items:{LIST_ITEMS}"));
    assert_eq!(item_count(&at), LIST_ITEMS);
    assert!(
        gadget_records(&collector).is_empty(),
        "{:?}",
        gadget_records(&collector)
    );

    let (over, _) = first_of(&format!("items:{}", LIST_ITEMS + 1));
    assert_eq!(item_count(&over), LIST_ITEMS, "the 513th is cut");
}

#[test]
fn an_image_of_the_most_bytes_is_kept_and_one_byte_more_is_not() {
    let big = crate::views::StoreKey::Bytes("big".into());
    let images = |message: &crate::views::ViewMessage| {
        let crate::views::ViewMessage::Update { images, .. } = message else {
            panic!("an update, got {message:?}");
        };
        images.contains_key(&big)
    };

    let (at, _) = first_of(&format!("image:{IMAGE_BYTES}"));
    assert!(images(&at));

    let (over, collector) = first_of(&format!("image:{}", IMAGE_BYTES + 1));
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

#[test]
fn bidirectional_controls_and_invisible_characters_do_not_reach_the_tree() {
    let (first, _) = first_of("bidi");

    let crate::views::ViewMessage::Update {
        tree: Some(tree), ..
    } = &first
    else {
        panic!("the tree is accepted, got {first:?}");
    };
    let drawn = format!("{tree:?}");
    for (name, code) in [
        ("right-to-left override", "202e"),
        ("isolate", "2066"),
        ("right-to-left mark", "200f"),
        ("arabic letter mark", "061c"),
        ("zero-width space", "200b"),
        ("tag character", "e0041"),
    ] {
        assert!(
            !drawn.to_lowercase().contains(code),
            "{name} (U+{code}) is in the tree: {drawn}"
        );
    }
}

#[test]
fn a_search_answer_with_bidirectional_controls_is_cleaned_as_well() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = default_hostile_bridge(tmp.path());

    let answer = bridge.search("hx:bidi", None);

    let Some(GadgetResponse::WithInline {
        inline: crate::commands::types::InlineAnswer::Offer(offer),
        ..
    }) = answer
    else {
        panic!("an inline view, got {answer:?}");
    };
    let drawn = format!("{offer:?}").to_lowercase();
    assert!(
        !drawn.contains("202e") && !drawn.contains("2066"),
        "{drawn}"
    );
}

// ---- the keys of a tree ----------------------------------

#[test]
fn two_items_with_one_key_leave_the_first_and_the_host_says_so() {
    let (first, collector) = first_of("dup-keys");

    assert_eq!(item_keys(&first), ["same"], "the second item is dropped");
    assert!(
        gadget_records(&collector)
            .iter()
            .any(|record| record.contains("earlier row")),
        "{:?}",
        gadget_records(&collector)
    );
}

// ---- the catalog -----------------------------------------

#[test]
fn a_catalog_over_the_cap_is_cut_and_the_gadget_is_told() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let sessions = Gadget::view_sessions(&*bridge).expect("sessions");
    let mut publish = |count: usize| {
        sessions.send(
            id,
            crate::views::UiEvent::Message(format!("publish:{count}")),
            None,
        );
        format!("{:?}", next_view_message(&mut received))
    };

    let within = publish(10);
    assert!(within.contains("accepted=true cut=0"), "{within}");

    // Past the cap of the list and within the cap of the tree: kept up to
    // the cap, and the gadget is told how many were cut.
    let over_the_list = publish(1_500);
    let expected = format!("accepted=true cut={}", 1_500 - LIST_ITEMS);
    assert!(over_the_list.contains(&expected), "{over_the_list}");

    // Past the cap of the tree: refused, and the gadget is told why.
    let over_the_tree = publish(TREE_NODES + 48);
    assert!(over_the_tree.contains("accepted=false"), "{over_the_tree}");
    assert!(over_the_tree.contains("the limit is"), "{over_the_tree}");
}

// ---- the time and the requests of a call -----------------

#[test]
fn a_view_update_that_loops_is_cut_and_the_gadget_is_turned_off() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = hostile_bridge(
        tmp.path(),
        crate::wasm::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(400),
            long: std::time::Duration::from_millis(400),
            quick_slow: std::time::Duration::from_millis(100),
            long_slow: std::time::Duration::from_millis(100),
            teardown: std::time::Duration::from_millis(200),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
        "https://granted.test",
    );
    let (id, _received, _) = open_hostile(&bridge, "nodes:3");
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        crate::views::UiEvent::Message("loop".into()),
        None,
    );

    assert!(
        lane.wait_idle(std::time::Duration::from_secs(10)),
        "the loop ended"
    );
    assert!(
        collector
            .records()
            .iter()
            .any(|record| record.message.contains("time limit")),
        "{:?}",
        gadget_records(&collector)
    );
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());
}

#[test]
fn a_gadget_that_notifies_its_view_two_hundred_times_is_held_to_a_queue_and_told_by_the_log() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = default_hostile_bridge(tmp.path());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");
    let sessions = Gadget::view_sessions(&*bridge).expect("sessions");

    sessions.send(id, crate::views::UiEvent::Message("storm".into()), None);
    // The notifies of a UI call are held while views run and for
    // `NOTIFY_HOLD` after, and a view call made meanwhile starts the hold
    // over, so the test lets the lane be quiet for longer than the hold.
    std::thread::sleep(crate::wasm::runtime::lane::NOTIFY_HOLD * 6);
    sessions.send(id, crate::views::UiEvent::Message("count".into()), None);
    let mut shown = String::new();
    while !shown.contains("taken=") {
        shown = format!("{:?}", next_view_message(&mut received));
    }

    let taken: usize = shown
        .split("taken=")
        .nth(1)
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|digits| digits.parse().ok())
        .expect("a count");
    assert_eq!(
        taken, 64,
        "a session holds 64 undelivered messages, the rest of the 200 notifies are dropped"
    );
    let dropped = gadget_records(&collector)
        .iter()
        .filter(|record| record.contains("Dropped a notify"))
        .count();
    assert_eq!(dropped, 200 - 64, "one record for each dropped notify");
}

#[test]
fn forty_requests_from_a_view_update_start_thirty_six_and_refuse_the_rest() {
    let server = httpmock::MockServer::start();
    let _never = server.mock(|when, then| {
        when.any_request();
        then.status(200).delay(std::time::Duration::from_secs(30));
    });
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, _) = hostile_bridge(tmp.path(), Default::default(), &server.base_url());
    let (id, mut received, _) = open_hostile(&bridge, "nodes:3");

    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        crate::views::UiEvent::Message(format!("http:{}:40", server.url("/slow"))),
        None,
    );

    // The call that answers is the one the update ran in.
    let answered = format!("{:?}", next_view_message(&mut received));
    assert!(answered.contains("started=36 refused=4"), "{answered}");
    assert!(answered.contains("Busy"), "{answered}");

    // The 36 waiting requests do not hold the turn-off.
    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());
    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        disabling.elapsed()
    );
}
