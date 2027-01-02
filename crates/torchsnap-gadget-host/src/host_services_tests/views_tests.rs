// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The views of a gadget and its settings page, driven through the host. The
//! views are those of the runtime's fixture components.

use crate::GadgetHost;
use crate::test_support::host_fixture::*;
use crate::test_support::host_fixture::{collecting_fixture, fixture_source, register_on};
use crate::test_support::mock_gadget::MockGadget;
use crate::views::view_frecency_key;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use torchsnap_gadget_manifest::test_support::gid;
use torchsnap_gadget_manifest::{GadgetId, ItemId};
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::Gadget;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

/// A gadget that answers one statistics item (`totals`) and one
/// action item (`clear`) of its settings page. The action reports a
/// failure.
struct SettingsPageGadget {
    id: GadgetId,
}

impl Gadget for SettingsPageGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    /// `totals` is a facts tree; `button` holds an actionable, which a
    /// stats tree may not.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        let tree = match item {
            "totals" => serde_json::to_value(totals()).expect("a facts tree writes"),
            "button" => serde_json::json!({ "actionable": { "key": "go", "label": "Go",
                "actions": { "primary": { "command": "go" } },
                "child": { "text": { "text": "Go" } } } }),
            _ => anyhow::bail!("no statistics \"{item}\""),
        };
        Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(
            tree.to_string(),
        ))
    }

    fn settings_action(
        &self,
        item: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        anyhow::ensure!(item == "clear", "no action \"{item}\"");
        Ok(
            torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply {
                message: Some("the cache is locked".into()),
            },
        )
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// A host over a `SettingsPageGadget` with the id `id`, started.
fn settings_page_fixture(id: &'static str) -> Fixture {
    let mut fixture = fixture();
    fixture.add_gadget(Arc::new(SettingsPageGadget { id: gid(id) }));
    start(&mut fixture);
    fixture
}

fn start(fixture: &mut Fixture) {
    fixture.host.initialize();
    for slot in &fixture.host.slots {
        slot.start();
    }
}

/// A started host that holds the fixture components `names`, with the
/// collector of its console.
fn views_fixture(names: &[&str]) -> (Fixture, torchsnap_base::console::Collector) {
    let (mut fixture, collector) = collecting_fixture();
    for name in names {
        register_on(&mut fixture, fixture_source(name));
    }
    start(&mut fixture);
    (fixture, collector)
}

/// The targets of the records of the calls into view sessions, in order.
fn view_calls(collector: &torchsnap_base::console::Collector) -> Vec<String> {
    collector
        .records()
        .iter()
        // `describe` is asked when the gadget starts, of no session.
        .filter(|record| {
            record.target.starts_with("gadget.ui.") && record.target != "gadget.ui.describe"
        })
        .map(|record| record.target.clone())
        .collect()
}

type ViewMessages =
    tokio::sync::mpsc::UnboundedReceiver<torchsnap_gadget_services::host_api::views::ViewMessage>;

/// The next message of a session, waited for at most ten seconds.
fn next_view_message(
    messages: &mut ViewMessages,
) -> torchsnap_gadget_services::host_api::views::ViewMessage {
    torchsnap_base::runtime::block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), messages.recv())
            .await
            .expect("a message comes")
            .expect("the lane keeps the channel open")
    })
}

/// The facts `SettingsPageGadget` answers for its `totals` item.
fn totals() -> torchsnap_ui_kit::Primitive<String> {
    use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
    use torchsnap_ui_kit::text::Line;
    facts(Facts {
        size: STATS_TEXT_SIZE,
        ..Facts::new(vec![Fact {
            label: Line::sanitized("Entries"),
            value: FactValue::Text(Line::sanitized("3")),
        }])
    })
}

/// The next message, which must be an update: its tree version and the
/// tree when it changed.
fn next_update(
    messages: &mut ViewMessages,
) -> (
    u64,
    Option<Arc<torchsnap_gadget_services::host_api::views::ViewTree>>,
) {
    match next_view_message(messages) {
        torchsnap_gadget_services::host_api::views::ViewMessage::Update {
            version, tree, ..
        } => (version, tree),
        other => panic!("an update, got {other:?}"),
    }
}

/// Where the item `key` of a tree stands.
fn item_path(tree: &torchsnap_gadget_services::host_api::views::ViewTree, key: &str) -> String {
    torchsnap_gadget_ui_host::index::index(&tree.tree)
        .actionables
        .iter()
        .find(|actionable| actionable.item && actionable.key == key)
        .unwrap_or_else(|| panic!("the tree holds the item {key}"))
        .path
        .clone()
}

/// A request to open `view` from the launcher with an empty query.
fn view_request(view: &str) -> torchsnap_gadget_services::host_api::views::OpenView {
    torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: view.into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

/// Opens `view` of `gadget` and takes its first tree.
fn open(
    host: &GadgetHost,
    gadget: &str,
    view: &str,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    ViewMessages,
    u64,
    Arc<torchsnap_gadget_services::host_api::views::ViewTree>,
) {
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let session = host
        .open_view(&gid(gadget), view_request(view), sink)
        .expect("the running gadget opens its view");
    let (version, tree) = next_update(&mut messages);
    (session, messages, version, tree.expect("the first tree"))
}

/// Opens the list of notes of `views-gadget`.
fn open_notes(
    host: &GadgetHost,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    ViewMessages,
    u64,
    Arc<torchsnap_gadget_services::host_api::views::ViewTree>,
) {
    open(host, "views-gadget", "list")
}

/// The keys of the items of a tree, in order.
fn item_keys(tree: &torchsnap_gadget_services::host_api::views::ViewTree) -> Vec<String> {
    torchsnap_gadget_ui_host::index::index(&tree.tree)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key.to_owned())
        .collect()
}

// =========================================================
// Refreshing a gadget's search results
// =========================================================

fn stamp_now() -> UserStamp {
    UserStamp {
        value: 1,
        user_event_at: std::time::Instant::now(),
    }
}

// =========================================================
// The views of a gadget and its settings page, driven through the host
// =========================================================

#[test]
fn a_views_declared_prefix_is_known_while_its_gadget_runs() {
    let mut fixture = fixture();
    let gadget =
        Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v ")), ("plain", None)]));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize();
    let host = &fixture.host;

    assert_eq!(
        host.view_prefix(&gid("notes"), "list").as_deref(),
        Some("v ")
    );
    assert_eq!(host.view_prefix(&gid("notes"), "plain"), None);
    assert_eq!(host.view_prefix(&gid("notes"), "nope"), None);
    assert_eq!(host.view_prefix(&gid("ghost"), "list"), None);
}

#[test]
fn a_view_opens_only_on_a_running_gadget_that_has_it() {
    let mut fixture = fixture();
    let gadget = Arc::new(
        MockGadget::new("notes")
            .with_views(&[("list", Some("v "))])
            .with_sessions(),
    );
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.add_gadget(Arc::new(MockGadget::new("ending")));
    fixture.host.initialize();
    let sink = || tokio::sync::mpsc::unbounded_channel().0;
    let host = &fixture.host;

    // Before its start a gadget has described no views, so none is missing.
    assert_eq!(
        host.open_view(&gid("notes"), view_request("nope"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed)
    );
    for slot in &host.slots {
        slot.start();
    }

    assert_eq!(
        host.open_view(&gid("notes"), view_request("nope"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::NoSuchView("nope".into()))
    );
    // Without sessions, as while a gadget's run ends, the views it lists no
    // longer say what it has.
    assert_eq!(
        host.open_view(&gid("ending"), view_request("nope"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed)
    );
    assert_eq!(
        host.open_view(&gid("notes"), view_request("list"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed),
        "the mock's sessions open none"
    );
    assert_eq!(
        host.open_view(&gid("ghost"), view_request("list"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed)
    );
    let session = torchsnap_gadget_services::host_api::views::SessionId(1);
    assert_eq!(
        host.send_view(
            &gid("notes"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("x".into()),
            None
        ),
        None
    );
    assert!(!host.activate_view(&gid("notes"), session, 1, "/x", Slot::Primary, stamp_now()));
    host.report_view_painted(&gid("notes"), session, 1);
    assert_eq!(
        host.open_view_link(&gid("notes"), session, 1, "/x", 0, stamp_now()),
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NotOpen)
    );
    host.want_view_excerpt(
        &gid("notes"),
        session,
        torchsnap_gadget_services::host_api::views::CollectionExcerpt {
            key_path: String::new(),
            start: 0,
            count: 50,
            selected: None,
            visible: 0..8,
        },
    );
    host.close_view(&gid("notes"), session);
}

#[test]
fn a_view_opens_through_the_host_and_shows_its_first_tree() {
    let (fixture, collector) = views_fixture(&["views-gadget"]);

    let (_session, _messages, version, tree) = open_notes(&fixture.host);

    assert_eq!(version, 1);
    assert_eq!(item_keys(&tree), ["milk", "bread"]);
    assert_eq!(view_calls(&collector), ["gadget.ui.open"]);
}

#[test]
fn activating_a_view_item_runs_its_action_and_records_its_use() {
    let (fixture, _collector) = views_fixture(&["views-gadget"]);
    let host = &fixture.host;
    let (session, mut messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    assert!(host.activate_view(
        &gid("views-gadget"),
        session,
        version,
        &milk,
        Slot::Primary,
        stamp_now()
    ));

    let (_, tree) = next_update(&mut messages);
    assert_eq!(
        item_keys(&tree.expect("the list with the run note")),
        ["milk", "bread", "ran milk"],
        "the view heard its action"
    );
    // The write goes to the blocking pool, so it lands after the call.
    crate::test_support::recording_gadget::wait_until("the frecency write of the item", || {
        host.frecency
            .top_items(&gid("views-gadget"), Some("list"), 10)
            .iter()
            .any(|item| item.item_id.as_str() == "milk")
    });
}

#[test]
fn activating_an_item_is_recorded_by_the_view_and_not_by_the_item() {
    let (fixture, collector) = views_fixture(&["views-gadget"]);
    let host = &fixture.host;
    let (session, _messages, version, tree) = open_notes(host);

    assert!(host.activate_view(
        &gid("views-gadget"),
        session,
        version,
        &item_path(&tree, "milk"),
        Slot::Primary,
        stamp_now()
    ));

    let ran: Vec<_> = collector
        .records()
        .into_iter()
        .filter(|record| record.target == "gadget.execute")
        .map(|record| {
            let keys: Vec<_> = record
                .fields
                .iter()
                .map(|(key, _)| key.to_string())
                .collect();
            (record.level, record.message.to_string(), keys)
        })
        .collect();
    assert_eq!(
        ran,
        [(
            torchsnap_base::console::Level::Debug,
            "Ran an item of the view list".to_owned(),
            vec!["view".to_owned(), "slot".to_owned()]
        )]
    );
}

#[test]
fn activating_an_item_of_a_view_that_does_not_ask_for_it_records_no_use() {
    let (fixture, _collector) = views_fixture(&["collection-gadget", "views-gadget"]);
    let host = &fixture.host;
    let (letters_session, _letters_messages, letters_version, letters_tree) =
        open(host, "collection-gadget", "letters");
    let (notes_session, _notes_messages, notes_version, notes_tree) = open_notes(host);

    assert!(host.activate_view(
        &gid("collection-gadget"),
        letters_session,
        letters_version,
        &item_path(&letters_tree, "letter 0"),
        // Its items only copy, which records a use as Enter does.
        Slot::Copy,
        stamp_now()
    ));
    assert!(host.activate_view(
        &gid("views-gadget"),
        notes_session,
        notes_version,
        &item_path(&notes_tree, "milk"),
        Slot::Primary,
        stamp_now()
    ));

    // Both writes go to the blocking pool; once the one that is due has
    // landed, the one that is not due had its chance to as well.
    crate::test_support::recording_gadget::wait_until("the frecency write of the item", || {
        host.frecency
            .top_items(&gid("views-gadget"), Some("list"), 10)
            .iter()
            .any(|item| item.item_id.as_str() == "milk")
    });
    let letters = host
        .frecency
        .top_items(&gid("collection-gadget"), Some("letters"), 1);
    assert!(letters.is_empty(), "{letters:?}");
}

#[test]
fn an_activation_the_session_cannot_take_is_dropped() {
    let (fixture, _collector) = views_fixture(&["views-gadget"]);
    let host = &fixture.host;
    let (session, _messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    for (version, path, slot) in [
        (version + 1, milk.as_str(), Slot::Primary),
        (version, "/nowhere", Slot::Primary),
        (version, milk.as_str(), Slot::Delete),
    ] {
        assert!(
            !host.activate_view(
                &gid("views-gadget"),
                session,
                version,
                path,
                slot,
                stamp_now()
            ),
            "{version} {path} {slot:?}"
        );
    }
}

#[test]
fn a_tree_the_launcher_painted_drops_the_actions_of_the_older_ones() {
    let (fixture, _collector) = views_fixture(&["views-gadget"]);
    let host = &fixture.host;
    let (session, mut messages, first, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");
    assert!(
        host.send_view(
            &gid("views-gadget"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("zz".into()),
            None
        )
        .is_some()
    );
    let (second, _) = next_update(&mut messages);
    assert!(second > first);
    assert!(
        host.activate_view(
            &gid("views-gadget"),
            session,
            first,
            &milk,
            Slot::Primary,
            stamp_now()
        ),
        "the first tree is held until a later one is painted"
    );

    host.report_view_painted(&gid("views-gadget"), session, second);

    assert!(!host.activate_view(
        &gid("views-gadget"),
        session,
        first,
        &milk,
        Slot::Primary,
        stamp_now()
    ));
}

#[test]
fn the_excerpt_the_launcher_shows_makes_the_view_call_again() {
    let (fixture, _collector) = views_fixture(&["collection-gadget"]);
    let host = &fixture.host;
    let (session, mut messages, _version, _tree) = open(host, "collection-gadget", "letters");

    host.want_view_excerpt(
        &gid("collection-gadget"),
        session,
        torchsnap_gadget_services::host_api::views::CollectionExcerpt {
            key_path: "letters".into(),
            start: 5_000,
            count: 50,
            selected: None,
            visible: 5_000..5_008,
        },
    );

    let (_, tree) = next_update(&mut messages);
    let tree = tree.expect("the list moved");
    assert_eq!(tree.collection("letters").expect("the list").offset, 5_000);
}

#[test]
fn closing_a_view_ends_its_session() {
    let (fixture, _collector) = views_fixture(&["views-gadget"]);
    let host = &fixture.host;
    let (session, _messages, _version, _tree) = open_notes(host);
    let query = || torchsnap_gadget_services::host_api::views::UiEvent::Query("m".into());
    assert!(
        host.send_view(&gid("views-gadget"), session, query(), None)
            .is_some()
    );

    host.close_view(&gid("views-gadget"), session);

    assert_eq!(
        host.send_view(&gid("views-gadget"), session, query(), None),
        None
    );
}

#[test]
fn a_view_reports_through_the_sink_and_opens_its_links_through_the_services() {
    let (fixture, _collector) = views_fixture(&["view-link-gadget"]);
    let host = &fixture.host;
    let docs = gid("view-link-gadget");
    let (session, mut messages, version, _tree) = open(host, "view-link-gadget", "docs");
    // The lane honours the effects of a call before it takes the next
    // one, so the answer to a second call says the first is done.
    assert!(
        host.send_view(
            &docs,
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("q".into()),
            None
        )
        .is_some()
    );
    next_update(&mut messages);

    assert_eq!(
        host.status
            .problems()
            .get("view-link-gadget")
            .map(String::as_str),
        Some("the docs are stale"),
        "the effects of the view reach the host's sink"
    );
    let opened = host
        .open_view_link(&docs, session, version, "/md/#0", 0, stamp_now())
        .expect("the https link opens");
    assert_eq!(opened.host(), "example.com");
    assert!(
        fixture.services.wait_for_call(
            "open_url https://example.com/docs",
            std::time::Duration::from_secs(10)
        ),
        "{:?}",
        fixture.services.calls()
    );
    assert_eq!(
        host.open_view_link(&docs, session, version, "/md", 1, stamp_now()),
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NoSuchLink)
    );
}

#[test]
fn the_stats_and_actions_of_a_settings_page_go_to_the_gadget_that_owns_them() {
    let fixture = settings_page_fixture("pager");
    let host = &fixture.host;

    let tree = host
        .stats(&gid("pager"), "totals")
        .expect("the gadget answers");
    assert_eq!(tree, totals());
    let error = host
        .stats(&gid("pager"), "other")
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no statistics \"other\"");
    let refused = host
        .stats(&gid("pager"), "button")
        .expect_err("a stats tree may hold nothing to run");
    assert!(
        format!("{refused:#}").contains("a tree the host refused"),
        "{refused:#}"
    );

    let reply = host
        .settings_action(&gid("pager"), "clear", None)
        .expect("answers");
    assert_eq!(reply.message.as_deref(), Some("the cache is locked"));
    let error = host
        .settings_action(&gid("pager"), "other", None)
        .expect_err("no such item");
    assert_eq!(format!("{error:#}"), "no action \"other\"");
}

#[test]
fn the_stats_and_actions_of_a_gadget_that_is_unknown_or_off_are_refused() {
    let fixture = settings_page_fixture("pager");
    let host = &fixture.host;

    let unknown = host.stats(&gid("ghost"), "totals").expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");
    let unknown = host
        .settings_action(&gid("ghost"), "clear", None)
        .expect_err("unknown");
    assert_eq!(unknown.to_string(), "unknown gadget source: ghost");

    host.slots[0].enabled.store(false, Ordering::SeqCst);
    let off = host.stats(&gid("pager"), "totals").expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
    let off = host
        .settings_action(&gid("pager"), "clear", None)
        .expect_err("off");
    assert_eq!(off.to_string(), "gadget `pager` is disabled");
}

#[test]
fn a_view_item_records_frecency_under_its_view_only_when_the_view_asks() {
    let activated =
        |item_key: Option<&str>| torchsnap_gadget_services::host_api::views::Activated {
            view: "calc".into(),
            item_key: item_key.map(str::to_owned),
            seq: 1,
        };
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Primary, true),
        Some(ItemId::new("view:calc:h1"))
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Copy, true),
        Some(ItemId::new("view:calc:h1"))
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::Primary, false),
        None
    );
    assert_eq!(
        view_frecency_key(&activated(Some("h1")), Slot::OpenSettings, true),
        None
    );
    assert_eq!(
        view_frecency_key(&activated(None), Slot::Primary, true),
        None,
        "an inline"
    );
}
