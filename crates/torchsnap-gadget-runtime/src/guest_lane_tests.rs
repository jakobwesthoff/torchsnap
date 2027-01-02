// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::permissions::OpenerPermissionsDef;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn a_warning_names_each_background_event_by_its_kind_and_identity() {
    let label = |event| background_label(&event);

    assert_eq!(
        label(Event::Setting {
            key: "theme".into(),
            value: "\"dark\"".into()
        }),
        Some("setting \"theme\"".to_owned())
    );
    assert_eq!(
        label(Event::Completed(7)),
        Some("completion of a request".to_owned())
    );
    assert_eq!(
        label(Event::Tick("fast".into())),
        Some("timer \"fast\"".to_owned())
    );
}

#[test]
fn an_event_with_a_caller_has_no_label() {
    for event in [
        Event::Action("do".into()),
        Event::SettingsAction("item".into()),
        Event::Shortcut("id".into()),
    ] {
        assert_eq!(background_label(&event), None, "{event:?}");
    }
}

// ----- markdown links ---------------------------------------------------

use torchsnap_gadget_services::caps::OpenerCap;
use torchsnap_gadget_services::host_api::host::HostError;
use torchsnap_gadget_services::host_api::views::LinkRefused;

/// Views whose opener takes `schemes` and reports each opened URL.
fn opening_views(schemes: &[&str]) -> (ViewTrees, std::sync::mpsc::Receiver<String>) {
    let (opened, receiver) = std::sync::mpsc::channel();
    let opened = std::sync::Mutex::new(opened);
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: schemes.iter().map(|scheme| (*scheme).to_owned()).collect(),
            open_path: false,
            reveal_path: false,
        },
        Box::new(move |url, _| {
            opened.lock().unwrap().send(url.to_owned()).unwrap();
            Ok(())
        }),
        Box::new(|_, _| Ok(())),
        Box::new(|_, _| Ok(())),
    );
    let views = ViewTrees {
        opener: Some(Arc::new(opener)),
        ..ViewTrees::new(gid("test-gadget"))
    };
    (views, receiver)
}

fn link(url: &str) -> torchsnap_gadget_ui::link::ValidLink {
    torchsnap_gadget_ui::link::parse(url).expect("a valid link")
}

#[test]
fn a_link_opens_off_the_caller_s_thread_when_its_scheme_is_granted() {
    let (views, opened) = opening_views(&["https"]);
    open_view_link(
        &views,
        &torchsnap_base::console::Collector::new(true).log(),
        &link("https://example.com"),
    )
    .expect("granted");
    assert_eq!(
        opened.recv_timeout(Duration::from_secs(10)).expect("opens"),
        "https://example.com"
    );
}

#[test]
fn a_link_of_a_scheme_not_granted_or_without_an_opener_is_refused() {
    let (views, opened) = opening_views(&["https"]);
    assert_eq!(
        open_view_link(
            &views,
            &torchsnap_base::console::Collector::new(true).log(),
            &link("http://example.com")
        ),
        Err(LinkRefused::Denied)
    );
    assert_eq!(
        open_view_link(
            &ViewTrees::new(gid("test-gadget")),
            &torchsnap_base::console::Collector::new(true).log(),
            &link("https://example.com")
        ),
        Err(LinkRefused::Denied),
        "a gadget without the opener permission opens no link"
    );
    assert!(opened.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_open_of_a_link_is_recorded_without_the_query_of_its_url() {
    let opener = OpenerCap::from_closures(
        OpenerPermissionsDef {
            schemes: vec!["https".to_owned()],
            open_path: false,
            reveal_path: false,
        },
        Box::new(|url, _| Err(HostError::OpenUrl(format!("no browser for {url}").into()))),
        Box::new(|_, _| Ok(())),
        Box::new(|_, _| Ok(())),
    );
    let views = ViewTrees {
        opener: Some(Arc::new(opener)),
        ..ViewTrees::new(gid("test-gadget"))
    };
    let collector = Collector::new(true);

    open_view_link(
        &views,
        &collector.log(),
        &link("https://torchsnap.app/docs?token=secret"),
    )
    .expect("granted");

    // The open runs on the blocking pool.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let record = loop {
        let found = collector
            .records()
            .into_iter()
            .find(|record| record.message.starts_with("Could not open a view's link"));
        if let Some(found) = found {
            break found;
        }
        assert!(std::time::Instant::now() < deadline, "no record came");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert!(
        record
            .message
            .contains("no browser for https://torchsnap.app/docs"),
        "{}",
        record.message
    );
    assert!(!format!("{record:?}").contains("secret"), "{record:?}");
}

// ----- the warnings and records of a view's tree ---------------------------

use crate::test_trees::tree_json;
use serde_json::json;
use torchsnap_base::console::Collector;
use torchsnap_gadget_ui::wire::TreeJson;

/// The level and text of the records written to `target`.
fn written(collector: &Collector, target: &str) -> Vec<(Level, String)> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == target)
        .map(|record| (record.level, record.message.clone()))
        .collect()
}

#[test]
fn an_icon_the_gate_refuses_is_a_warning_of_the_lane_and_the_tree_stays_valid() {
    let collector = Collector::new(true);
    let tree = tree_json(&json!({ "icon": { "icon": { "app": "com.example.app" } } }));

    let reply = take_view(
        &ViewTrees::new(gid("test-gadget")),
        &collector.log(),
        SessionId(1),
        &tree,
    );

    assert!(matches!(reply, TreeReply::Valid(_)));
    let warned = written(&collector, "gadget.lane");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].0, Level::Warn);
    assert!(
        warned[0].1.contains("com.example.app") && warned[0].1.contains("app-icons"),
        "{}",
        warned[0].1
    );
}

#[test]
fn a_tree_the_check_refuses_is_written_every_time() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let refused = TreeJson::from_json("{}");

    for _ in 0..2 {
        let reply = take_view(&views, &collector.log(), SessionId(1), &refused);
        assert!(matches!(reply, TreeReply::Refused(_)));
    }

    let records = written(&collector, "gadget.ui");
    assert_eq!(records.len(), 2, "{records:?}");
    assert!(records.iter().all(|(_, text)| text.starts_with("refused")));
}

#[test]
fn links_past_the_trees_cap_are_a_warning_and_keep_their_text() {
    let (views, _opened) = opening_views(&["https"]);
    let collector = Collector::new(true);
    let cap = torchsnap_gadget_ui_host::model::Caps::HOST.markdown_links();
    let source: String = (0..=cap)
        .map(|n| format!("[link {n}](https://example.com/{n}) "))
        .collect();
    let tree = tree_json(&json!({ "markdown": { "source": source } }));

    let reply = take_view(&views, &collector.log(), SessionId(1), &tree);

    let TreeReply::Valid(view) = reply else {
        panic!("the tree is taken");
    };
    assert_eq!(
        view.actions.links.values().map(Vec::len).sum::<usize>(),
        cap,
        "the cap keeps its links"
    );
    let warned = written(&collector, "gadget.ui");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0].0, Level::Warn);
    assert!(
        warned[0]
            .1
            .contains(&format!("links after the first {cap}")),
        "{}",
        warned[0].1
    );
}

// ----- a key's picture is the newest bytes sent under it -------------------

/// What the lane stores for a call that sent `bytes` under `key`.
fn take_picture(
    views: &ViewTrees,
    collector: &Collector,
    session: SessionId,
    key: &str,
    bytes: &[u8],
) -> Arc<[u8]> {
    let sent = vec![(key.to_owned(), Arc::<[u8]>::from(bytes))];
    let mut taken = take_images(views, &collector.log(), session, sent, &TreeReply::Same);
    let picture = taken.remove(0).1;
    Arc::clone(picture.held().expect("sent bytes are held"))
}

#[test]
fn a_second_picture_under_a_known_key_replaces_the_first_and_is_reported_once() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let one = SessionId(1);

    let first = take_picture(&views, &collector, one, "clip-42", b"picture A");
    assert!(written(&collector, "gadget.ui").is_empty());

    let second = take_picture(&views, &collector, one, "clip-42", b"picture B");
    assert_eq!(&*second, b"picture B", "the new bytes are the picture");
    assert!(!Arc::ptr_eq(&first, &second));
    let reported = written(&collector, "gadget.ui");
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert_eq!(reported[0].0, Level::Warn);
    let text = &reported[0].1;
    assert!(text.contains("clip-42"), "{text}");
    assert!(text.contains("Replaced"), "{text}");
    assert!(text.contains("new key"), "{text}");

    // A gadget that resends every tree repeats the second picture, in the
    // same allocation or a new one: neither makes another record, and the
    // allocation handed on stays the same.
    let again = take_picture(&views, &collector, one, "clip-42", b"picture B");
    assert!(Arc::ptr_eq(&second, &again));
    // The first picture again replaces the second, and the key was
    // reported already.
    let back = take_picture(&views, &collector, one, "clip-42", b"picture A");
    assert_eq!(&*back, b"picture A");
    assert_eq!(written(&collector, "gadget.ui").len(), 1);
}

#[test]
fn the_same_bytes_under_a_known_key_are_the_silent_resend() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let first = take_picture(&views, &collector, SessionId(1), "k", b"picture");

    let again = take_picture(&views, &collector, SessionId(1), "k", b"picture");

    assert!(Arc::ptr_eq(&first, &again));
    assert!(written(&collector, "gadget.ui").is_empty());
}

#[test]
fn a_changed_picture_is_reported_once_for_each_key() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let one = SessionId(1);
    let _held: Vec<_> = ["a", "b"]
        .iter()
        .map(|key| take_picture(&views, &collector, one, key, b"old"))
        .collect();

    for key in ["a", "b", "a", "b"] {
        let shown = take_picture(&views, &collector, one, key, b"new");
        assert_eq!(&*shown, b"new");
    }

    let reported = written(&collector, "gadget.ui");
    assert_eq!(reported.len(), 2, "{reported:?}");
    assert!(reported[0].1.contains("\"a\"") && reported[1].1.contains("\"b\""));
}

#[test]
fn a_picture_of_the_same_length_but_other_bytes_is_a_replacement() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let held = take_picture(&views, &collector, SessionId(1), "k", b"aaaa");

    let replaced = take_picture(&views, &collector, SessionId(1), "k", b"aaab");

    assert_eq!(&*replaced, b"aaab");
    assert!(!Arc::ptr_eq(&held, &replaced));
    assert_eq!(written(&collector, "gadget.ui").len(), 1);
}

#[test]
fn a_key_is_reported_for_each_session_and_a_new_session_starts_afresh() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let _a = take_picture(&views, &collector, SessionId(1), "k", b"A");

    let other = take_picture(&views, &collector, SessionId(2), "k", b"B");
    assert_eq!(&*other, b"B");
    assert!(written(&collector, "gadget.ui").is_empty());

    let replaced = take_picture(&views, &collector, SessionId(1), "k", b"B");
    assert_eq!(&*replaced, b"B");
    assert_eq!(written(&collector, "gadget.ui").len(), 1);
    views.images.forget(SessionId(1));
    let _fresh = take_picture(&views, &collector, SessionId(1), "k", b"A");
    take_picture(&views, &collector, SessionId(1), "k", b"B");
    assert_eq!(
        written(&collector, "gadget.ui").len(),
        2,
        "a closed session's report does not outlive it"
    );
}

#[test]
fn a_key_the_lane_let_go_of_takes_new_bytes_without_a_report() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    drop(take_picture(&views, &collector, SessionId(1), "k", b"A"));

    let fresh = take_picture(&views, &collector, SessionId(1), "k", b"B");

    assert_eq!(&*fresh, b"B");
    assert!(written(&collector, "gadget.ui").is_empty());
}

#[test]
fn a_session_shown_on_a_settings_page_is_checked_as_a_settings_view() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let scrolling = tree_json(&json!({ "div": { "key": "pane", "overflow": { "y": "auto" } } }));

    views.begin(SessionId(1), torchsnap_gadget_ui::Surface::Launcher);
    views.begin(SessionId(2), torchsnap_gadget_ui::Surface::Settings);

    let launcher = take_view(&views, &collector.log(), SessionId(1), &scrolling);
    assert!(matches!(launcher, TreeReply::Valid(_)), "{launcher:?}");
    let settings = take_view(&views, &collector.log(), SessionId(2), &scrolling);
    let TreeReply::Refused(reason) = settings else {
        panic!("a page has no room for a scrolling div");
    };
    assert!(reason.contains("a scrolling div"), "{reason}");

    views.end(SessionId(2));
    let after = take_view(&views, &collector.log(), SessionId(2), &scrolling);
    assert!(
        matches!(after, TreeReply::Valid(_)),
        "an ended session is forgotten"
    );
}

// ----- a session's records are in its thread -------------------------------

/// The threads of every record written to `target`.
fn threads_of(collector: &Collector, target: &str) -> Vec<Vec<String>> {
    collector
        .records()
        .iter()
        .filter(|record| record.target == target)
        .map(|record| record.threads.iter().map(ToString::to_string).collect())
        .collect()
}

#[test]
fn the_warnings_and_the_refusal_of_a_tree_are_in_the_thread_of_its_session() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let icon = tree_json(&json!({ "icon": { "icon": { "app": "com.example.app" } } }));

    take_view(&views, &collector.log(), SessionId(4), &icon);
    take_view(
        &views,
        &collector.log(),
        SessionId(5),
        &TreeJson::from_json("{}"),
    );

    assert_eq!(threads_of(&collector, "gadget.lane"), [["session:4"]]);
    assert_eq!(threads_of(&collector, "gadget.ui"), [["session:5"]]);
}

#[test]
fn a_picture_warning_is_in_the_thread_of_its_session() {
    let collector = Collector::new(true);
    let views = ViewTrees::new(gid("test-gadget"));
    let one = SessionId(3);

    // The first picture stays alive, as the lane's copy of it does: the
    // intake judges a resend by the picture it still holds.
    let _first = take_picture(&views, &collector, one, "clip-42", b"picture A");
    take_picture(&views, &collector, one, "clip-42", b"picture B");

    assert_eq!(threads_of(&collector, "gadget.ui"), [["session:3"]]);
}
