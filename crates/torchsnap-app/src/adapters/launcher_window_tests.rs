// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's view calls over the real gadget host. A click or a key
//! press in the window builds the `UserActivation` a view's action needs,
//! and the port under it is the adapter that drives a gadget's views. Only
//! the search is cut short, and the host's messages reach the window when
//! the test hands them over, so the window's executor stays deterministic.

use std::sync::{Arc, Mutex};
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use torchsnap_base::error::SharedError;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;

use super::launcher::CoreLauncher;
use super::launcher::tests::{
    item_keys, launcher_with_fixtures, launcher_with_notes, wait_until_the_prefix_routes,
};
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    ActionAnswer, CollectionExcerpt, IconBytes, LauncherPort, Route, SearchHandle, SearchMessage,
    SearchSink, ViewHandle, ViewMessage, ViewSink, ViewTree,
};
use crate::windows::launcher::Launcher;
use crate::windows::launcher::lifecycle::LauncherServices;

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
    /// The open view's handle, held weakly so that the window's drop of it
    /// still closes the session.
    view: Mutex<Option<std::sync::Weak<dyn ViewHandle>>>,
    activations: Arc<Mutex<Vec<Call>>>,
    links: Arc<Mutex<Vec<Call>>>,
    /// The activation of the window's last click, which a test hands to the
    /// adapter again to ask about trees the window never activated.
    activation: Arc<Mutex<Option<crate::ports::activation::UserActivation>>>,
}

impl CorePort {
    fn new(core: CoreLauncher) -> Arc<Self> {
        Arc::new(Self {
            core: Arc::new(core),
            window_sink: Mutex::new(None),
            inbox: Mutex::new(None),
            view: Mutex::new(None),
            activations: Arc::default(),
            links: Arc::default(),
            activation: Arc::default(),
        })
    }

    /// The handle the window holds, for a call of the test's own.
    fn view(&self) -> Arc<dyn ViewHandle> {
        self.view
            .lock()
            .expect("no test thread panics while holding the lock")
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .expect("the window holds a view")
    }

    fn activation(&self) -> crate::ports::activation::UserActivation {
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
    ) -> Result<ActionAnswer, SharedError> {
        self.core.execute(entry, slot, stamp)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<ActionAnswer, SharedError> {
        self.core.execute_inline(owner, key, serial, slot, stamp)
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        self.core.icon_bytes(icon)
    }

    fn decode_source(
        &self,
        owner: &GadgetId,
        icon: &EntryIcon,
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
        gadget: &torchsnap_gadget_manifest::GadgetId,
        request: crate::ports::launcher::OpenView,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, crate::ports::launcher::OpenRefused> {
        let (sender, inbox) = std::sync::mpsc::channel();
        let view: Arc<dyn ViewHandle> = Arc::from(self.core.open_view(
            gadget,
            request,
            Box::new(move |message| {
                torchsnap_base::best_effort::discard(
                    sender.send(message),
                    "a finished test stops listening",
                );
            }),
        )?);
        *self
            .window_sink
            .lock()
            .expect("no test thread panics while holding the lock") = Some(sink);
        *self
            .inbox
            .lock()
            .expect("no test thread panics while holding the lock") = Some(inbox);
        *self
            .view
            .lock()
            .expect("no test thread panics while holding the lock") = Some(Arc::downgrade(&view));
        Ok(Box::new(WatchedView {
            view,
            activations: Arc::clone(&self.activations),
            links: Arc::clone(&self.links),
            activation: Arc::clone(&self.activation),
        }))
    }
}

/// The real handle, with a note of each activation and link the window
/// asked for.
struct WatchedView {
    view: Arc<dyn ViewHandle>,
    activations: Arc<Mutex<Vec<Call>>>,
    links: Arc<Mutex<Vec<Call>>>,
    activation: Arc<Mutex<Option<crate::ports::activation::UserActivation>>>,
}

impl WatchedView {
    fn note(
        &self,
        calls: &Mutex<Vec<Call>>,
        activation: crate::ports::activation::UserActivation,
        call: Call,
    ) {
        *self
            .activation
            .lock()
            .expect("no test thread panics while holding the lock") = Some(activation);
        calls
            .lock()
            .expect("no test thread panics while holding the lock")
            .push(call);
    }
}

impl ViewHandle for WatchedView {
    fn gadget(&self) -> &GadgetId {
        self.view.gadget()
    }

    fn id(&self) -> crate::ports::launcher::SessionId {
        self.view.id()
    }

    fn send(
        &self,
        input: crate::ports::launcher::ViewInput,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        self.view.send(input, stamp)
    }

    fn activate(
        &self,
        version: u64,
        path: &str,
        slot: Slot,
        activation: crate::ports::activation::UserActivation,
    ) -> bool {
        let taken = self.view.activate(version, path, slot, activation);
        self.note(
            &self.activations,
            activation,
            Call {
                version,
                path: path.to_owned(),
                index: None,
                taken,
            },
        );
        taken
    }

    fn report_painted(&self, version: u64) {
        self.view.report_painted(version);
    }

    fn want_excerpt(&self, excerpt: CollectionExcerpt) {
        self.view.want_excerpt(excerpt);
    }

    fn open_link(
        &self,
        version: u64,
        path: &str,
        index: usize,
        activation: crate::ports::activation::UserActivation,
    ) -> bool {
        let taken = self.view.open_link(version, path, index, activation);
        self.note(
            &self.links,
            activation,
            Call {
                version,
                path: path.to_owned(),
                index: Some(index),
                taken,
            },
        );
        taken
    }

    fn dismiss(
        &self,
        version: u64,
        path: &str,
        activation: crate::ports::activation::UserActivation,
    ) -> bool {
        self.view.dismiss(version, path, activation)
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
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = crate::test_support::settings::settings_model(
            crate::test_support::settings::FakeSettings::new([]),
            cx,
        );
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
    });
    cx.add_window_view(Launcher::new)
}

fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

/// The launcher on the list of notes with its first tree painted.
struct OnNotes {
    port: Arc<CorePort>,
    tree: Arc<ViewTree>,
    launcher: Entity<Launcher>,
    /// Holds the host's files for the whole test.
    _dir: tempfile::TempDir,
}

fn on_notes_view(cx: &mut TestAppContext) -> (OnNotes, &mut VisualTestContext) {
    let (core, _collector, dir) = launcher_with_notes();
    let port = CorePort::new(core);
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "v ", cx);
    let tree = port.deliver_next().expect("the first tree");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let on_notes = OnNotes {
        port,
        tree,
        launcher,
        _dir: dir,
    };
    (on_notes, cx)
}

/// Hands the window the host's messages up to the first whose tree
/// `matches`.
fn deliver_until(port: &CorePort, matches: impl Fn(&ViewTree) -> bool) {
    while !port.deliver_next().is_some_and(|tree| matches(&tree)) {}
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
    let (notes, cx) = on_notes_view(cx);

    press_enter(cx);

    // The view shows the run it heard of in its next tree.
    deliver_until(&notes.port, |tree| item_keys(tree).contains(&"ran milk"));
    let activations = CorePort::calls(&notes.port.activations);
    assert_eq!(activations.len(), 1, "{activations:?}");
    assert_eq!(activations[0].path, path_of_item(&notes.tree, "milk"));
    assert!(activations[0].taken);
}

#[gpui::test]
fn the_host_drops_an_activation_of_a_tree_it_never_sent(cx: &mut TestAppContext) {
    let (notes, cx) = on_notes_view(cx);
    press_enter(cx);
    let first = CorePort::calls(&notes.port.activations)[0].version;
    let milk = path_of_item(&notes.tree, "milk");

    assert!(!notes.port.view().activate(
        first + 100,
        &milk,
        Slot::Primary,
        notes.port.activation()
    ));
}

#[gpui::test]
fn an_older_tree_stays_active_until_the_window_reports_a_newer_one_painted(
    cx: &mut TestAppContext,
) {
    let (notes, cx) = on_notes_view(cx);
    press_enter(cx);
    let first = CorePort::calls(&notes.port.activations)[0].version;
    let milk = path_of_item(&notes.tree, "milk");
    assert!(
        notes
            .port
            .view()
            .activate(first, &milk, Slot::Primary, notes.port.activation()),
        "the first tree is held until a later one is painted"
    );

    // A query no item matches gives the view a second tree, after the
    // answers to the two actions.
    type_query(&notes.launcher, "v zz", cx);
    // The actions change the tree too, so the wait is for the empty list.
    deliver_until(&notes.port, |tree| item_keys(tree).is_empty());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert!(
        !notes
            .port
            .view()
            .activate(first, &milk, Slot::Primary, notes.port.activation())
    );
}

// =========================================================
// Links
// =========================================================

#[gpui::test]
fn a_click_on_a_link_opens_it_through_the_host_and_a_link_the_tree_lacks_is_refused(
    cx: &mut TestAppContext,
) {
    let (core, _collector, _dir) = launcher_with_fixtures(&["view-link-gadget"]);
    wait_until_the_prefix_routes(&core, "dd ");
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
        opened_missing = port
            .view()
            .open_link(links[0].version, "/md/#0", 1, port.activation());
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
