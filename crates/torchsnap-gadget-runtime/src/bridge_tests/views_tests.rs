// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The view sessions of a gadget.

use super::super::*;
use super::support::*;

/// The key path of the collection fixture's list.
const LETTERS: &str = "letters";

fn enabled_views_bridge(tmp: &std::path::Path) -> WasmGadgetBridge {
    let bridge = test_bridge("views-gadget", tmp).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    bridge
}

// ----- the collection excerpt through a real guest ---------------

fn open_letters(
    bridge: &WasmGadgetBridge,
    remembered: Option<&str>,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    Views,
    torchsnap_gadget_services::host_api::views::ViewMessage,
) {
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "letters".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: remembered.map(|key| {
                    torchsnap_gadget_services::host_api::views::RememberedItem {
                        key_path: LETTERS.to_owned(),
                        key: key.to_owned(),
                    }
                }),
            },
            sink,
        )
        .expect("opens");
    let first = next_view_message(&mut received);
    (id, received, first)
}

fn offset_of(message: &torchsnap_gadget_services::host_api::views::ViewMessage) -> u32 {
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update {
        tree: Some(tree), ..
    } = message
    else {
        panic!("an update with a tree, got {message:?}");
    };
    tree.collection(LETTERS).expect("the list").offset
}

fn excerpt(
    start: u32,
    count: u32,
) -> torchsnap_gadget_services::host_api::views::CollectionExcerpt {
    torchsnap_gadget_services::host_api::views::CollectionExcerpt {
        key_path: LETTERS.to_owned(),
        start,
        count,
        selected: None,
        visible: start..start + 8,
    }
}

/// The first console record of `collector` from now on that
/// `matches`, waited for at most ten seconds.
fn next_record_matching(
    collector: &torchsnap_base::console::Collector,
    matches: impl Fn(&torchsnap_base::console::Record) -> bool,
) -> Option<Arc<torchsnap_base::console::Record>> {
    let mut subscription = collector.subscribe().expect("collecting");
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let batch = subscription.next(64).await.ok()?;
                if let Some(record) = batch.records.into_iter().find(|record| matches(record)) {
                    return Some(record);
                }
            }
        })
        .await
        .ok()
        .flatten()
    })
}

/// The records of the guest's `ui.close` and `disable` calls, in order.
fn closes_and_disables(collector: &torchsnap_base::console::Collector) -> Vec<&'static str> {
    collector
        .records()
        .iter()
        .filter_map(|record| {
            if record.message.contains("closed a view") {
                Some("close")
            } else if record.message.contains("isabled") {
                Some("disable")
            } else {
                None
            }
        })
        .collect()
}

fn open_view(
    bridge: &WasmGadgetBridge,
    view: &str,
) -> (torchsnap_gadget_services::host_api::views::SessionId, Views) {
    let (sink, received) = tokio::sync::mpsc::unbounded_channel();
    let id = Gadget::view_sessions(bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: view.into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    (id, received)
}

/// A bridge whose disable cuts a running call after 200 ms.
fn cutting_views_bridge(
    tmp: &std::path::Path,
) -> (Arc<WasmGadgetBridge>, torchsnap_base::console::Collector) {
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp);
    let bridge = bridge.with_teardown_times(
        std::time::Duration::from_millis(200),
        std::time::Duration::from_secs(1),
    );
    Gadget::enable(&bridge).expect("enables");
    (Arc::new(bridge), collector)
}

/// Open the list and send it the looping message; returns once the
/// lane runs the loop.
fn spin_the_list(bridge: &WasmGadgetBridge) -> Views {
    let (id, received) = open_list(bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    Gadget::view_sessions(bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Spin\"".into()),
        None,
    );
    let instance = bridge.current_instance().expect("an instance");
    let since = std::time::Instant::now();
    while instance.running_for().is_none() {
        assert!(
            since.elapsed() < std::time::Duration::from_secs(10),
            "the loop never started"
        );
        std::thread::yield_now();
    }
    received
}

// =========================================================
// View sessions
// =========================================================

#[test]
fn an_excerpt_ask_reaches_the_guest_and_its_tree_answers_it() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    let (id, mut received, first) = open_letters(&bridge, None);
    assert_eq!(offset_of(&first), 0);
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");

    sessions.want_excerpt(id, excerpt(5_000, 60));
    let scrolled = next_view_message(&mut received);
    assert_eq!(offset_of(&scrolled), 5_000);
    assert_eq!(item_keys(&scrolled).len(), 60);

    // A call for another reason keeps the excerpt where it is.
    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Selected(Some(
            torchsnap_gadget_ui::Selection::new("letters", "letter 5001"),
        )),
        None,
    );
    let kept = next_view_message(&mut received);
    assert!(
        matches!(
            &kept,
            torchsnap_gadget_services::host_api::views::ViewMessage::Update { tree: None, .. }
        ),
        "the same excerpt, so the same tree: {kept:?}"
    );
}

#[test]
fn image_bytes_from_the_guest_are_kept_within_the_limit_for_one_image() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    Gadget::view_sessions(&bridge)
        .expect("an enabled gadget has sessions")
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "pictures".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update { tree, images, .. } =
        next_view_message(&mut received)
    else {
        panic!("the first tree");
    };
    assert!(tree.is_some());
    let small = torchsnap_gadget_services::host_api::views::ImageSource::Key("small".into());
    assert_eq!(
        images
            .get(&small)
            .and_then(torchsnap_gadget_services::host_api::views::Picture::held)
            .map(|bytes| &**bytes),
        Some(&[1u8, 2, 3][..])
    );
    assert!(
        !images.contains_key(
            &torchsnap_gadget_services::host_api::views::ImageSource::Key("large".into())
        ),
        "one byte over 8 MiB is refused"
    );
    let refused = collector
        .records()
        .iter()
        .any(|record| record.message.contains("\"large\"") && record.message.contains("8 MiB"));
    assert!(refused, "the refusal is written to the console");
}

#[test]
fn a_search_inline_from_the_guest_carries_its_package_picture_and_its_links_as_text() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());

    let Some(GadgetResponse::WithInline {
        inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Offer(offer),
        results: None,
    }) = bridge.search("anything", None, SearchOrder::of_a_first_search())
    else {
        panic!("the fixture offers an inline view");
    };

    let picture = std::fs::read(std::path::Path::new(FIXTURE_ROOT).join("images-gadget/pic.png"))
        .expect("the fixture's picture");
    assert_eq!(
        offer
            .images
            .get(&torchsnap_gadget_services::host_api::views::ImageSource::Asset("pic.png".into()))
            .and_then(torchsnap_gadget_services::host_api::views::Picture::held)
            .map(|bytes| &**bytes),
        Some(&picture[..]),
        "the package picture comes with the offer"
    );
    let note = offer
        .markdown
        .get("/#0/note/#0")
        .expect("the note is parsed");
    let torchsnap_markdown::Block::Paragraph(runs) = &note.blocks[0] else {
        panic!("a paragraph: {note:?}");
    };
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(texts.concat(), "See docs for more");
    assert!(
        runs.iter().all(|run| run.link.is_none()),
        "a search's inline opens no link: {runs:?}"
    );
    // The package picture loaded: no warning names a failed image file.
    let warned = warnings(&collector);
    assert!(
        !warned.iter().any(|warning| warning.contains("image file")),
        "{warned:?}"
    );
}

#[test]
fn markdown_links_from_the_guest_open_only_as_the_link_rule_and_the_opener_allow() {
    use torchsnap_gadget_services::host_api::views::LinkRefused;
    const WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

    let tmp = tempfile::tempdir().expect("tempdir");
    let host =
        Arc::new(torchsnap_gadget_services::host_api::host::testing::RecordingHost::default());
    let caps = Arc::new(torchsnap_gadget_services::caps::ProvisionedCaps {
        opener: Some(Arc::new(
            torchsnap_gadget_services::caps::OpenerCap::from_services(
                Arc::clone(&host)
                    as Arc<dyn torchsnap_gadget_services::host_api::host::HostServices>,
                torchsnap_gadget_manifest::permissions::OpenerPermissionsDef {
                    schemes: vec!["https".into()],
                    open_path: false,
                    reveal_path: false,
                },
            ),
        )),
        ..test_caps_inner()
    });
    let (bridge, collector) = collecting_bridge_with("images-gadget", tmp.path(), caps);
    let sessions = Gadget::view_sessions(&bridge).expect("an enabled gadget has sessions");
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    let id = sessions
        .open(
            torchsnap_gadget_services::host_api::views::OpenView {
                surface: Default::default(),
                view: "notes".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let torchsnap_gadget_services::host_api::views::ViewMessage::Update {
        version,
        tree: Some(tree),
        ..
    } = next_view_message(&mut received)
    else {
        panic!("the first tree");
    };

    // The parsed document keeps all three texts; the target the link
    // rule refuses is gone, and so is the one the opener does not
    // grant.
    let document = tree
        .markdown
        .get("/#0/md/#0")
        .expect("the markdown node is parsed");
    let torchsnap_markdown::Block::Paragraph(inlines) = &document.blocks[0] else {
        panic!("one paragraph");
    };
    let target_of = |text: &str| {
        inlines
            .iter()
            .find(|inline| inline.text.contains(text))
            .unwrap_or_else(|| panic!("the text {text} stays"))
            .link
            .clone()
    };
    assert_eq!(
        target_of("docs").as_deref(),
        Some("https://example.com/docs")
    );
    assert_eq!(target_of("apple"), None);
    assert_eq!(target_of("plain"), None, "the opener grants https only");

    let user = || torchsnap_gadget_services::host_api::user_stamp::UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    };
    let opened = sessions
        .open_link(id, version, "/#0/md/#0", 0, user())
        .expect("the https link opens");
    assert_eq!(opened.host(), "example.com");
    assert!(host.wait_for_call("open_url https://example.com/docs", WAIT_TIMEOUT));
    assert_eq!(
        sessions.open_link(id, version, "/#0/md/#0", 1, user()),
        Err(LinkRefused::NoSuchLink),
        "neither refused target is a link"
    );

    *host.open_url_error.lock().expect("not poisoned") = Some("no browser".into());
    let failed = std::thread::scope(|scope| {
        let waiter = scope.spawn(|| {
            next_record_matching(&collector, |record| record.message.contains("did not open"))
        });
        sessions
            .open_link(id, version, "/#0/md/#0", 0, user())
            .expect("the check passes; the open fails later");
        waiter.join().expect("the waiter ends")
    })
    .expect("a failed open is written to the console");
    assert!(
        failed.message.contains("https://example.com/docs")
            && failed.message.contains("no browser"),
        "the record names the link and the host's cause: {}",
        failed.message
    );
}

#[test]
fn a_view_opens_around_the_key_the_launcher_remembered() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
    Gadget::enable(&bridge).expect("enables");
    let (_, _, first) = open_letters(&bridge, Some("letter 7000"));
    assert!(item_keys(&first).contains(&"letter 7000".to_owned()));
    assert_eq!(offset_of(&first), 6_975);
}

#[test]
fn open_then_update_then_close_reach_the_gadget_in_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (id, mut received) = open_list(&bridge);
    let sessions = Gadget::view_sessions(&bridge).expect("sessions");

    sessions.send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Query("mi".into()),
        None,
    );
    assert_eq!(item_keys(&next_view_message(&mut received)), ["milk"]);

    sessions.close(id);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    // The SDK forgot the session, so a further event reaches no view.
    assert_eq!(
        sessions.send(
            id,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
            None
        ),
        None
    );
}

#[test]
fn a_trapping_view_call_crashes_the_gadget_and_ends_the_session_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Panic\"".into()),
        None,
    );

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Crashed,
                ..
            }
        ),
        "{ended:?}"
    );
    // Whatever the drain still had to send is out once it is idle.
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(received.try_recv().is_err(), "nothing follows the end");
    assert!(bridge.lane().is_none(), "the crash took the lane");
}

#[test]
fn session_ids_go_on_counting_after_the_gadget_was_off_and_on() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (first, _first_views) = open_list(&bridge);

    Gadget::disable(&bridge);
    Gadget::enable(&bridge).expect("enables again");
    let (second, _second_views) = open_list(&bridge);

    assert!(second > first, "{second:?} after {first:?}");
}

#[test]
fn disable_ends_every_session_once_and_pays_the_close_it_owes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, mut received) = open_list(&bridge);

    Gadget::disable(&bridge);

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(received.try_recv().is_err(), "one end only");
    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

#[test]
fn quit_after_shutdown_began_still_ends_the_sessions_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = enabled_views_bridge(tmp.path());
    let (_id, mut received) = open_list(&bridge);

    Gadget::begin_shutdown(&bridge);
    Gadget::disable(&bridge);

    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(received.try_recv().is_err(), "one end only");
}

#[test]
fn quit_after_shutdown_began_closes_an_open_session_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::begin_shutdown(&bridge);
    Gadget::disable_by(
        &bridge,
        std::time::Instant::now() + std::time::Duration::from_secs(10),
    );

    assert!(matches!(
        next_view_message(&mut received),
        torchsnap_gadget_services::host_api::views::ViewMessage::Ended { .. }
    ));
    assert!(received.try_recv().is_err(), "one end only");
    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

#[test]
fn a_crash_ends_every_session_as_crashed_without_close() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (id, mut received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");

    Gadget::view_sessions(&bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"Panic\"".into()),
        None,
    );
    let ended = next_view_message(&mut received);
    assert!(
        matches!(
            ended,
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Crashed,
                ..
            }
        ),
        "{ended:?}"
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
    assert!(received.try_recv().is_err(), "nothing follows the end");
    Gadget::disable(&bridge);

    assert!(
        !closes_and_disables(&collector).contains(&"close"),
        "a crashed store takes no close"
    );
}

#[test]
fn disable_calls_close_once_per_opened_session_when_the_instance_stopped() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    Gadget::disable(&bridge);

    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
    assert!(lane.take_owed_closes().is_empty(), "each close ran once");
}

#[test]
fn disable_calls_no_close_for_a_session_whose_open_never_ran() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let lane = bridge.lane().expect("lane");
    // Held, so the open waits in its queue when the disable comes.
    lane.hold();
    let (_id, mut received) = open_view(&bridge, "list");

    Gadget::disable(&bridge);

    assert!(matches!(
        next_view_message(&mut received),
        torchsnap_gadget_services::host_api::views::ViewMessage::Ended { .. }
    ));
    assert_eq!(closes_and_disables(&collector), ["disable"]);
}

/// The closes a turn-off owes the open views run as teardown calls: a
/// view whose `close` loops holds the turn-off for the short teardown
/// limit, not for a view call's limit.
#[test]
fn a_view_close_that_loops_at_a_turn_off_is_cut_at_the_teardown_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bridge = views_bridge_under(
        tmp.path(),
        crate::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(5),
            teardown: std::time::Duration::from_millis(200),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        },
    );
    let (id, _received) = open_list(&bridge);
    let lane = bridge.lane().expect("lane");
    Gadget::view_sessions(&*bridge).expect("sessions").send(
        id,
        torchsnap_gadget_services::host_api::views::UiEvent::Action("\"StickOnClose\"".into()),
        None,
    );
    assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(3),
        "the close ran to the view limit: {:?}",
        disabling.elapsed()
    );
}

#[test]
fn a_gadget_looping_in_a_view_update_does_not_block_disable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = cutting_views_bridge(tmp.path());
    let _received = spin_the_list(&bridge);
    let lane = bridge.lane().expect("lane");

    let disabling = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || turning_off.disable());

    assert!(
        disabling.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        disabling.elapsed()
    );
    assert!(
        closes_and_disables(&collector).is_empty(),
        "the stuck path calls neither close nor disable: {:?}",
        closes_and_disables(&collector)
    );
    // The turn-off gives up on a call that goes on, so only an idle lane
    // shows that the loop was cut.
    assert!(lane.wait_idle(std::time::Duration::from_secs(5)));
}

#[test]
fn a_gadget_looping_in_a_view_update_does_not_block_quit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = cutting_views_bridge(tmp.path());
    let _received = spin_the_list(&bridge);
    let lane = bridge.lane().expect("lane");

    let quitting = std::time::Instant::now();
    let turning_off = Arc::clone(&bridge);
    finishes_within_ten_seconds(move || {
        Gadget::begin_shutdown(&*turning_off);
        Gadget::disable_by(
            &*turning_off,
            std::time::Instant::now() + std::time::Duration::from_secs(2),
        );
    });

    assert!(
        quitting.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        quitting.elapsed()
    );
    assert!(closes_and_disables(&collector).is_empty());
    // The turn-off gives up on a call that goes on, so only an idle lane
    // shows that the loop was cut.
    assert!(lane.wait_idle(std::time::Duration::from_secs(5)));
}

#[test]
fn quit_calls_close_once_per_opened_session_before_disable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
    Gadget::enable(&bridge).expect("enables");
    let (_id, _received) = open_list(&bridge);
    assert!(
        bridge
            .lane()
            .expect("lane")
            .wait_idle(std::time::Duration::from_secs(10))
    );

    Gadget::begin_shutdown(&bridge);
    Gadget::disable_by(
        &bridge,
        std::time::Instant::now() + std::time::Duration::from_secs(2),
    );

    assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
}

#[test]
fn a_stored_blob_comes_as_a_picture_with_a_view_and_with_a_search_inline() {
    use torchsnap_gadget_services::host_api::views::{ImageSource, OpenView, Picture, ViewMessage};
    let tmp = tempfile::tempdir().expect("tempdir");
    let sql = torchsnap_gadget_services::caps::SqlStorageCap::new(
        tmp.path().join("storage.sqlite3"),
        Vec::new(),
        std::time::Duration::from_secs(10),
    );
    let (bridge, collector) = collecting_bridge_with(
        "blobs-gadget",
        tmp.path(),
        test_caps_with_sql(Some(Arc::new(sql))),
    );
    let stored = ImageSource::Blob("pic".to_owned());
    let picture = std::fs::read(std::path::Path::new(FIXTURE_ROOT).join("images-gadget/pic.png"))
        .expect("the stored picture");

    let Some(GadgetResponse::WithInline {
        inline: torchsnap_gadget_services::host_api::commands::types::InlineAnswer::Offer(offer),
        ..
    }) = bridge.search("picture", None, SearchOrder::of_a_first_search())
    else {
        panic!("the fixture offers an inline view");
    };
    let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
    Gadget::view_sessions(&bridge)
        .expect("an enabled gadget has sessions")
        .open(
            OpenView {
                surface: Default::default(),
                view: "pictures".into(),
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            },
            sink,
        )
        .expect("opens");
    let ViewMessage::Update { images, .. } = next_view_message(&mut received) else {
        panic!("the first tree");
    };

    for held in [offer.images.get(&stored), images.get(&stored)] {
        let Some(Picture::Stored(blob)) = held else {
            panic!("a stored picture: {held:?}, {:?}", warnings(&collector));
        };
        let bounds = torchsnap_base::blob::ReadBounds {
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
            abort: None,
        };
        assert_eq!(
            blob.read_at(0, picture.len(), &bounds).expect("reads"),
            picture
        );
    }
}
