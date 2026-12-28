// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The views and settings page of a native gadget.

use super::super::tests::MockGadget;
use super::super::*;
use super::support::*;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::NativeOutcome;
use torchsnap_gadget_services::host_api::gadget_contract::ErasedSearch;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

/// A native view that is one markdown link, and reports a problem as
/// it opens.
struct DocsView;

impl torchsnap_gadget_ui::View for DocsView {
    const NAME: &'static str = "docs";
    type Context = ();
    type Msg = ();

    fn open(
        _context: &(),
        _request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
        Ok((
            DocsView,
            torchsnap_gadget_ui::Cmd::report_problem("the docs are stale"),
        ))
    }

    fn update(
        &mut self,
        _context: &(),
        _event: torchsnap_gadget_ui::Event<()>,
    ) -> torchsnap_gadget_ui::Cmd<()> {
        torchsnap_gadget_ui::Cmd::none()
    }

    /// The markdown inside a div keyed `md`, since a markdown node takes
    /// no key of its own.
    fn view(&self) -> torchsnap_gadget_ui::ui::Primitive<()> {
        use torchsnap_gadget_ui::ui::{self, primitives};
        ui::Primitive::from(primitives::DivProps {
            key: Some("md".into()),
            children: vec![ui::Primitive::from(primitives::MarkdownProps {
                source: ui::Block::sanitized("[docs](https://example.com/docs)"),
            })],
            ..primitives::DivProps::default()
        })
    }
}

/// A native view of one item, whose activation the host does not
/// record as a use.
struct PlainListView;

impl torchsnap_gadget_ui::View for PlainListView {
    const NAME: &'static str = "plain";
    type Context = ();
    type Msg = ();

    fn open(
        _context: &(),
        _request: torchsnap_gadget_ui::OpenRequest,
    ) -> Result<(Self, torchsnap_gadget_ui::Cmd<()>), String> {
        Ok((PlainListView, torchsnap_gadget_ui::Cmd::none()))
    }

    fn update(
        &mut self,
        _context: &(),
        _event: torchsnap_gadget_ui::Event<()>,
    ) -> torchsnap_gadget_ui::Cmd<()> {
        torchsnap_gadget_ui::Cmd::none()
    }

    fn view(&self) -> torchsnap_gadget_ui::ui::Primitive<()> {
        use torchsnap_gadget_ui::ui;
        let row = ui::list_entry(ui::ListEntry {
            actions: ui::Actions::new().primary("Run", ()),
            ..ui::ListEntry::new("one", ui::Line::sanitized("one"))
        });
        ui::list(ui::List::new(
            "items",
            ui::Line::sanitized("Items"),
            vec![row],
        ))
    }
}

/// A native gadget that runs `ui` as its views and answers one
/// statistics item (`totals`) and one action item (`clear`) of its
/// settings page. The action reports a failure.
struct NativeGadget {
    id: GadgetId,
    ui: Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>>,
}

impl ErasedSearch for NativeGadget {
    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for NativeGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn ui(&self) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>> {
        self.ui.clone()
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
                notice: None,
            },
        )
    }
}

/// A host over native gadgets, each started, as `(id, views)`.
fn native_fixture(
    gadgets: Vec<(
        &'static str,
        Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>>,
    )>,
) -> Fixture {
    let mut fixture = fixture();
    for (id, ui) in gadgets {
        fixture.add_gadget(Arc::new(NativeGadget { id: gid(id), ui }));
    }
    fixture.host.initialize_and_start();
    for slot in &fixture.host.slots {
        slot.start();
    }
    fixture
}

fn notes_fixture(
    notes: &Arc<torchsnap_gadget_services::host_api::views::native::testing::Notes>,
) -> Fixture {
    let views = torchsnap_gadget_services::host_api::views::ViewHost::<
        torchsnap_gadget_services::host_api::views::native::testing::NotesView,
    >::new(Arc::clone(notes));
    native_fixture(vec![("notes", Some(Arc::new(views)))])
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

/// The facts the native fixture answers for its `totals` item.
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

fn open_notes(
    host: &GadgetHost,
) -> (
    torchsnap_gadget_services::host_api::views::SessionId,
    ViewMessages,
    u64,
    Arc<torchsnap_gadget_services::host_api::views::ViewTree>,
) {
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let session = host
        .open_view(
            &gid("notes"),
            torchsnap_gadget_services::host_api::views::native::testing::request("notes", ""),
            sink,
        )
        .expect("the running gadget opens its view");
    let (version, tree) = next_update(&mut messages);
    (session, messages, version, tree.expect("the first tree"))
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
// The views and settings page of a native gadget, driven through the host
// =========================================================

#[test]
fn a_views_declared_prefix_is_known_while_its_gadget_runs() {
    let mut fixture = fixture();
    let gadget =
        Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v ")), ("plain", None)]));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize_and_start();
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
    let gadget = Arc::new(MockGadget::new("notes").with_views(&[("list", Some("v "))]));
    fixture.add_gadget(Arc::clone(&gadget) as Arc<dyn Gadget>);
    fixture.host.initialize_and_start();
    let request = |view: &str| torchsnap_gadget_services::host_api::views::OpenView {
        surface: Default::default(),
        view: view.into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    };
    let sink = || tokio::sync::mpsc::unbounded_channel().0;
    let host = &fixture.host;

    assert_eq!(
        host.open_view(&gid("notes"), request("nope"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::NoSuchView("nope".into()))
    );
    assert_eq!(
        host.open_view(&gid("notes"), request("list"), sink()),
        Err(torchsnap_gadget_services::host_api::views::OpenRefused::Closed),
        "the mock runs no sessions"
    );
    assert_eq!(
        host.open_view(&gid("ghost"), request("list"), sink()),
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
fn a_native_view_opens_through_the_host_and_shows_its_first_tree() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&[
        "milk", "bread",
    ]);
    let fixture = notes_fixture(&notes);

    let (_session, _messages, version, tree) = open_notes(&fixture.host);

    assert_eq!(version, 1);
    let keys: Vec<&str> = torchsnap_gadget_ui_host::index::index(&tree.tree)
        .actionables
        .iter()
        .filter(|actionable| actionable.item)
        .map(|actionable| actionable.key)
        .collect();
    assert_eq!(keys, ["milk", "bread"]);
    assert!(notes.take_log().iter().any(|line| line == "open:"));
}

#[test]
fn activating_a_view_item_runs_its_action_and_records_its_use() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    assert!(host.activate_view(
        &gid("notes"),
        session,
        version,
        &milk,
        Slot::Primary,
        stamp_now()
    ));

    next_update(&mut messages);
    assert!(
        notes
            .take_log()
            .iter()
            .any(|line| line.contains("Add(\"milk\")")),
        "the view heard its action"
    );
    // The write goes to the blocking pool, so it lands after the call.
    super::super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
        host.frecency.score(&address("notes", "view:notes:milk")) > 0
    });
}

#[test]
fn activating_an_item_of_a_view_that_does_not_ask_for_it_records_no_use() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let views = torchsnap_gadget_services::host_api::views::ViewHost::<
        torchsnap_gadget_services::host_api::views::native::testing::NotesView,
    >::new(Arc::clone(&notes));
    let plain =
        torchsnap_gadget_services::host_api::views::ViewHost::<PlainListView>::new(Arc::new(()));
    let fixture = native_fixture(vec![
        ("lists", Some(Arc::new(plain))),
        ("notes", Some(Arc::new(views))),
    ]);
    let host = &fixture.host;
    let open = |gadget: &str, view: &str| {
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let session = host
            .open_view(
                &gid(gadget),
                torchsnap_gadget_services::host_api::views::native::testing::request(view, ""),
                sink,
            )
            .expect("opens");
        let (version, tree) = next_update(&mut messages);
        (session, version, tree.expect("a tree"), messages)
    };
    let (plain_session, plain_version, plain_tree, _plain_messages) = open("lists", "plain");
    let (notes_session, notes_version, notes_tree, _notes_messages) = open("notes", "notes");

    assert!(host.activate_view(
        &gid("lists"),
        plain_session,
        plain_version,
        &item_path(&plain_tree, "one"),
        Slot::Primary,
        stamp_now()
    ));
    assert!(host.activate_view(
        &gid("notes"),
        notes_session,
        notes_version,
        &item_path(&notes_tree, "milk"),
        Slot::Primary,
        stamp_now()
    ));

    // Both writes go to the blocking pool; once the one that is due has
    // landed, the one that is not due had its chance to as well.
    super::super::tests::setting_dispatch::wait_until("the frecency write of the item", || {
        host.frecency.score(&address("notes", "view:notes:milk")) > 0
    });
    assert_eq!(host.frecency.score(&address("lists", "view:plain:one")), 0);
}

#[test]
fn an_activation_the_session_cannot_take_is_dropped() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, _messages, version, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");

    for (version, path, slot) in [
        (version + 1, milk.as_str(), Slot::Primary),
        (version, "/nowhere", Slot::Primary),
        (version, milk.as_str(), Slot::Delete),
    ] {
        assert!(
            !host.activate_view(&gid("notes"), session, version, path, slot, stamp_now()),
            "{version} {path} {slot:?}"
        );
    }
}

#[test]
fn a_tree_the_launcher_painted_drops_the_actions_of_the_older_ones() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, first, tree) = open_notes(host);
    let milk = item_path(&tree, "milk");
    assert!(
        host.send_view(
            &gid("notes"),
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
            &gid("notes"),
            session,
            first,
            &milk,
            Slot::Primary,
            stamp_now()
        ),
        "the first tree is held until a later one is painted"
    );

    host.report_view_painted(&gid("notes"), session, second);

    assert!(!host.activate_view(
        &gid("notes"),
        session,
        first,
        &milk,
        Slot::Primary,
        stamp_now()
    ));
}

#[test]
fn the_excerpt_the_launcher_shows_makes_the_view_call_again() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, mut messages, _version, _tree) = open_notes(host);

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

    next_update(&mut messages);
}

#[test]
fn closing_a_view_ends_its_session() {
    let notes = torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
    let fixture = notes_fixture(&notes);
    let host = &fixture.host;
    let (session, _messages, _version, _tree) = open_notes(host);
    let query = || torchsnap_gadget_services::host_api::views::UiEvent::Query("m".into());
    assert!(
        host.send_view(&gid("notes"), session, query(), None)
            .is_some()
    );

    host.close_view(&gid("notes"), session);

    assert_eq!(host.send_view(&gid("notes"), session, query(), None), None);
}

#[test]
fn a_native_view_reports_through_the_sink_and_opens_its_links_through_the_services() {
    let docs = Arc::new(torchsnap_gadget_services::host_api::views::ViewHost::<
        DocsView,
    >::new(Arc::new(())));
    let fixture = native_fixture(vec![("docs", Some(docs))]);
    let host = &fixture.host;
    let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
    let session = host
        .open_view(
            &gid("docs"),
            torchsnap_gadget_services::host_api::views::native::testing::request("docs", ""),
            sink,
        )
        .expect("opens");
    let (version, _) = next_update(&mut messages);
    // The lane honours the effects of a call before it takes the next
    // one, so the answer to a second call says the first is done.
    assert!(
        host.send_view(
            &gid("docs"),
            session,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("q".into()),
            None
        )
        .is_some()
    );
    next_update(&mut messages);

    assert_eq!(
        host.status.problems().get("docs").map(String::as_str),
        Some("the docs are stale"),
        "the effects of the view reach the host's sink"
    );
    let opened = host
        .open_view_link(&gid("docs"), session, version, "/md/#0", 0, stamp_now())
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
        host.open_view_link(&gid("docs"), session, version, "/md", 1, stamp_now()),
        Err(torchsnap_gadget_services::host_api::views::LinkRefused::NoSuchLink)
    );
}

#[test]
fn the_stats_and_actions_of_a_settings_page_go_to_the_gadget_that_owns_them() {
    let fixture = native_fixture(vec![("pager", None)]);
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
    let fixture = native_fixture(vec![("pager", None)]);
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
