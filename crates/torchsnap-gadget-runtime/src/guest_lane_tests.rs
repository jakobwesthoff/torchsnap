// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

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
    assert_eq!(label(Event::Completed(7)), Some("request 7".to_owned()));
    assert_eq!(
        label(Event::Tick("fast".into())),
        Some("timer \"fast\"".to_owned())
    );
}

#[test]
fn an_event_with_a_caller_or_its_own_record_has_no_label() {
    for event in [
        Event::Action("do".into()),
        Event::SettingsAction("item".into()),
        Event::Shortcut("id".into()),
        Event::Scheduled("task".into()),
    ] {
        assert_eq!(background_label(&event), None, "{event:?}");
    }
}

// ----- markdown links ---------------------------------------------------

use torchsnap_caps::{OpenerCap, OpenerPermissions};
use torchsnap_host_api::views::LinkRefused;

/// Views whose opener takes `schemes` and reports each opened URL.
fn opening_views(schemes: &[&str]) -> (ViewTrees, std::sync::mpsc::Receiver<String>) {
    let (opened, receiver) = std::sync::mpsc::channel();
    let opened = std::sync::Mutex::new(opened);
    let opener = OpenerCap::from_closures(
        OpenerPermissions {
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
        ..ViewTrees::default()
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
        &torchsnap_console::Collector::new(true).log(),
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
            &torchsnap_console::Collector::new(true).log(),
            &link("http://example.com")
        ),
        Err(LinkRefused::NotPermitted)
    );
    assert_eq!(
        open_view_link(
            &ViewTrees::default(),
            &torchsnap_console::Collector::new(true).log(),
            &link("https://example.com")
        ),
        Err(LinkRefused::NotPermitted),
        "a gadget without the opener permission opens no link"
    );
    assert!(opened.try_recv().is_err());
}

// ----- the warnings and records of a view's tree ---------------------------

use crate::test_trees::tree_json;
use serde_json::json;
use torchsnap_console::Collector;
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
    let tree = tree_json(&json!({ "icon": { "icon": { "app_icon": "com.example.app" } } }));

    let reply = take_view(&ViewTrees::default(), &collector.log(), SessionId(1), &tree);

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
    let views = ViewTrees::default();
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
        warned[0].1.contains(&format!("more than {cap} links")),
        "{}",
        warned[0].1
    );
}
