// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's view calls over the real gadget host. A click or a key
//! press in the window builds the `UserActivation` a view's action needs,
//! and the port under it is the adapter that drives a native gadget's
//! views. Only the search is cut short, and the host's messages reach the
//! window when the test hands them over, so the window's executor stays
//! deterministic.

use std::sync::{Arc, Mutex};
use torchsnap_gadget_runtime::manifest::{EntryRef, GadgetId};
use torchsnap_ui_kit::{Icon, Slot};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use torchsnap_base::error::SharedError;
use torchsnap_builtin_gadgets::UserStamp;
use torchsnap_ui::assets::HeroIconAssets;

use super::launcher::CoreLauncher;
use super::launcher::tests::{Heard, launcher_with_docs, launcher_with_items};
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    IconBytes, LauncherPort, PostAction, Route, SearchHandle, SearchMessage, SearchSink,
    ViewExcerpt, ViewMessage, ViewSession, ViewSink, ViewTree,
};
use crate::windows::launcher::Launcher;
use crate::windows::launcher::session::LauncherWindow;

// =========================================================
// A port that hands the host's messages over on request
// =========================================================

/// One call of `activate` or `open_view_link` the window made.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    version: u64,
    path: String,
    /// The link's number in its markdown, for a link.
    index: Option<usize>,
    /// Whether the host took it.
    taken: bool,
}

/// [`CoreLauncher`] under the window. The host's messages of a view wait
/// in `inbox` until [`CorePort::deliver_next`] gives the next one to the
/// window's own sink.
struct CorePort {
    core: Arc<CoreLauncher>,
    window_sink: Mutex<Option<ViewSink>>,
    inbox: Mutex<Option<std::sync::mpsc::Receiver<ViewMessage>>>,
    session: Mutex<Option<ViewSession>>,
    activations: Mutex<Vec<Call>>,
    links: Mutex<Vec<Call>>,
    /// The activation of the window's last click, which a test hands to the
    /// adapter again to ask about trees the window never activated.
    activation: Mutex<Option<crate::views::activation::UserActivation>>,
}

impl CorePort {
    fn new(core: CoreLauncher) -> Arc<Self> {
        Arc::new(Self {
            core: Arc::new(core),
            window_sink: Mutex::new(None),
            inbox: Mutex::new(None),
            session: Mutex::new(None),
            activations: Mutex::new(Vec::new()),
            links: Mutex::new(Vec::new()),
            activation: Mutex::new(None),
        })
    }

    fn session(&self) -> ViewSession {
        self.session
            .lock()
            .expect("no test thread panics while holding the lock")
            .clone()
            .expect("the window opened a view")
    }

    fn activation(&self) -> crate::views::activation::UserActivation {
        self.activation
            .lock()
            .expect("no test thread panics while holding the lock")
            .expect("the window activated an action")
    }

    /// Hands the next message the host sent for the open view to the
    /// window, and returns its tree when it brought one. The host sends
    /// from its own threads, so the test waits on the channel, for ten
    /// seconds at most.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test waits for a host thread, which no GPUI executor drives"
    )]
    fn deliver_next(&self) -> Option<Arc<ViewTree>> {
        let message = self
            .inbox
            .lock()
            .expect("no test thread panics while holding the lock")
            .as_ref()
            .expect("the window opened a view")
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the host sends a message");
        let tree = match &message {
            ViewMessage::Update { tree, .. } => tree.clone(),
            other => panic!("an update, got {other:?}"),
        };
        let sink = self
            .window_sink
            .lock()
            .expect("no test thread panics while holding the lock");
        sink.as_ref().expect("the window opened a view")(message);
        tree
    }

    fn calls(calls: &Mutex<Vec<Call>>) -> Vec<Call> {
        calls
            .lock()
            .expect("no test thread panics while holding the lock")
            .clone()
    }
}

impl LauncherPort for CorePort {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.core.execute(entry, slot, stamp)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.core.execute_inline(owner, key, serial, slot, stamp)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        self.core.icon_bytes(icon)
    }

    fn is_host_icon(&self, icon: &Icon) -> bool {
        self.core.is_host_icon(icon)
    }

    fn decode_source(
        &self,
        owner: &GadgetId,
        icon: &Icon,
    ) -> torchsnap_gadget_services::images::image_pool::DecodeSource {
        self.core.decode_source(owner, icon)
    }

    fn route(&self, query: &str) -> Route {
        self.core.route(query)
    }

    fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        self.core.view_prefix(gadget, view)
    }

    fn open_view(
        &self,
        request: crate::ports::launcher::OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, crate::ports::launcher::OpenRefused> {
        let (sender, inbox) = std::sync::mpsc::channel();
        let session = self.core.open_view(
            request,
            Box::new(move |message| {
                torchsnap_base::best_effort::discard(
                    sender.send(message),
                    "a finished test stops listening",
                );
            }),
        )?;
        *self
            .window_sink
            .lock()
            .expect("no test thread panics while holding the lock") = Some(sink);
        *self
            .inbox
            .lock()
            .expect("no test thread panics while holding the lock") = Some(inbox);
        *self
            .session
            .lock()
            .expect("no test thread panics while holding the lock") = Some(session.clone());
        Ok(session)
    }

    fn send(
        &self,
        session: &ViewSession,
        input: crate::ports::launcher::ViewInput,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        self.core.send(session, input, stamp)
    }

    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        let taken = self.core.activate(session, version, path, slot, activation);
        *self
            .activation
            .lock()
            .expect("no test thread panics while holding the lock") = Some(activation);
        self.activations
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(Call {
                version,
                path: path.to_owned(),
                index: None,
                taken,
            });
        taken
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.core.report_painted(session, version);
    }

    fn collection_excerpt(&self, session: &ViewSession, excerpt: ViewExcerpt) {
        self.core.collection_excerpt(session, excerpt);
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        let taken = self
            .core
            .open_view_link(session, version, path, index, activation);
        *self
            .activation
            .lock()
            .expect("no test thread panics while holding the lock") = Some(activation);
        self.links
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(Call {
                version,
                path: path.to_owned(),
                index: Some(index),
                taken,
            });
        taken
    }

    fn close(&self, session: &ViewSession) {
        self.core.close(session);
    }
}

// =========================================================
// Helpers
// =========================================================

fn launcher<'a>(
    port: &Arc<CorePort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(crate::keymap::all_bindings(gpui::OperatingSystem::Mac, cx));
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = crate::test_support::settings::settings_model(
            crate::test_support::settings::FakeSettings::new([]),
            cx,
        );
        cx.set_global(
            LauncherWindow::new(
                port.clone(),
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            )
            .on_test_executor(),
        );
    });
    cx.add_window_view(Launcher::new)
}

fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

/// The launcher on the items view with its first tree painted.
struct OnItems {
    heard: Arc<Heard>,
    port: Arc<CorePort>,
    tree: Arc<ViewTree>,
    launcher: Entity<Launcher>,
    /// Holds the host's files for the whole test.
    _dir: tempfile::TempDir,
}

fn on_items_view(cx: &mut TestAppContext) -> (OnItems, &mut VisualTestContext) {
    let (core, heard, dir) = launcher_with_items();
    let port = CorePort::new(core);
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "ii ", cx);
    let tree = port.deliver_next().expect("the first tree");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let on_items = OnItems {
        heard,
        port,
        tree,
        launcher,
        _dir: dir,
    };
    (on_items, cx)
}

/// Where the item `key` of a tree's list or grid stands.
fn path_of_item(tree: &ViewTree, key: &str) -> String {
    tree.actions
        .actionables
        .iter()
        .find(|(_, entry)| entry.item && entry.key == key)
        .unwrap_or_else(|| panic!("the list holds {key}"))
        .0
        .clone()
}

// =========================================================
// Actions
// =========================================================

fn press_enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn the_enter_key_runs_the_action_of_the_selected_item_in_the_gadget_through_the_host(
    cx: &mut TestAppContext,
) {
    let (items, cx) = on_items_view(cx);

    press_enter(cx);

    assert!(items.heard.hears("msg:run milk"));
    let activations = CorePort::calls(&items.port.activations);
    assert_eq!(activations.len(), 1, "{activations:?}");
    assert_eq!(activations[0].path, path_of_item(&items.tree, "milk"));
    assert!(activations[0].taken);
}

#[gpui::test]
fn the_host_drops_an_activation_of_a_tree_it_never_sent(cx: &mut TestAppContext) {
    let (items, cx) = on_items_view(cx);
    press_enter(cx);
    let first = CorePort::calls(&items.port.activations)[0].version;
    let milk = path_of_item(&items.tree, "milk");

    assert!(!items.port.core.activate(
        &items.port.session(),
        first + 100,
        &milk,
        Slot::Primary,
        items.port.activation()
    ));
}

#[gpui::test]
fn an_older_tree_stays_active_until_the_window_reports_a_newer_one_painted(
    cx: &mut TestAppContext,
) {
    let (items, cx) = on_items_view(cx);
    press_enter(cx);
    let first = CorePort::calls(&items.port.activations)[0].version;
    let milk = path_of_item(&items.tree, "milk");
    assert!(
        items.port.core.activate(
            &items.port.session(),
            first,
            &milk,
            Slot::Primary,
            items.port.activation()
        ),
        "the first tree is held until a later one is painted"
    );

    // A query no item matches gives the view a second tree, after the
    // answers to the two actions.
    type_query(&items.launcher, "ii zz", cx);
    while items.port.deliver_next().is_none() {}
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert!(!items.port.core.activate(
        &items.port.session(),
        first,
        &milk,
        Slot::Primary,
        items.port.activation()
    ));
}

// =========================================================
// Links
// =========================================================

#[gpui::test]
fn a_click_on_a_link_opens_it_through_the_host_and_a_link_the_tree_lacks_is_refused(
    cx: &mut TestAppContext,
) {
    let (core, _dir) = launcher_with_docs();
    let port = CorePort::new(core);
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "dd ", cx);
    port.deliver_next();
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the paragraph is drawn");
    cx.simulate_click(
        paragraph.origin + gpui::point(gpui::px(3.), gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();

    let links = CorePort::calls(&port.links);
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(
        (links[0].path.as_str(), links[0].index),
        ("/md/#0", Some(0))
    );
    assert!(links[0].taken);
    let mut opened_missing = true;
    let records = crate::test_support::log_capture::logged_during(|| {
        opened_missing = port.core.open_view_link(
            &port.session(),
            links[0].version,
            "/md/#0",
            1,
            port.activation(),
        );
    });
    assert!(!opened_missing);
    let refusal = records
        .iter()
        .find(|record| record.message.contains("link 1 of /md/#0"))
        .unwrap_or_else(|| panic!("a record of the refusal: {records:?}"));
    assert_eq!(refusal.level, log::Level::Debug);
    assert!(
        refusal.message.contains("the tree holds no such link"),
        "{}",
        refusal.message
    );
}
