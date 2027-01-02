// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeLauncher`: a scripted `LauncherPort` that records its calls.
//!
//! A new one does nothing: a search finds nothing, an action runs and keeps
//! the launcher open, no icon can be read, no query leads to a view and every
//! view is refused. A test scripts what it needs before it hands the fake to
//! the launcher.

use std::sync::{Arc, Mutex, MutexGuard};

use torchsnap_base::error::SharedError;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Slot;

use crate::ports::launcher::{
    ActionAnswer, IconBytes, LauncherPort, OpenRefused, OpenView, ResultSource, Route,
    SearchHandle, SearchMessage, SearchSink, SessionId, SourcedEntry, ViewHandle, ViewMessage,
    ViewSink,
};
use crate::shell::registry::LauncherControl;
use crate::test_support::hits;
use crate::test_support::ids::gid;
use crate::test_support::views::{ViewCall, ViewRecorder};

type Outcome = Result<ActionAnswer, SharedError>;

/// What the fake answers to a call, from what the call was about.
type Script<Asked, Answer> = Box<dyn Fn(&Asked) -> Answer + Send + Sync>;

pub struct FakeLauncher {
    search: Search,
    execute: Script<EntryRef, Outcome>,
    /// Gets the key of the inline view.
    execute_inline: Script<str, Outcome>,
    icon_bytes: Script<EntryIcon, Option<IconBytes>>,
    /// Prefixes that lead to a view, as `(prefix, gadget, view)`.
    routes: Vec<(String, GadgetId, String)>,
    /// Prefixes that lead to the search of a gadget.
    search_prefixes: Vec<(String, GadgetId)>,
    /// The prefix a view declares, as `(prefix, gadget, view)`.
    declared: Vec<(String, GadgetId, String)>,
    /// Views the gadgets do not describe.
    missing_views: Vec<String>,
    one_live_session: bool,
    /// The sessions opened and what the launcher asked of each.
    pub views: ViewRecorder,
    state: Mutex<State>,
}

enum Search {
    /// What a query answers, at once.
    Answered(Script<str, Vec<SearchMessage>>),
    /// The test answers through [`FakeLauncher::send`].
    Held,
}

struct State {
    searches: Vec<String>,
    /// The sink of each held search, in order.
    sinks: Vec<Arc<SearchSink>>,
    executed: Vec<(String, Slot)>,
    /// The number of the interaction each action of a row came with.
    action_stamps: Vec<u64>,
    /// By owner, key, serial and slot.
    inline_actions: Vec<(String, String, u64, Slot)>,
    /// The names of the threads that ran the actions, rows and inline view
    /// alike, in call order.
    action_threads: Vec<Option<String>>,
    /// The same for the icon reads.
    icon_read_threads: Vec<Option<String>>,
    routes_asked: usize,
    views_asked: usize,
    refuses_views: bool,
}

impl Default for FakeLauncher {
    fn default() -> Self {
        Self {
            search: Search::Answered(Box::new(|_| vec![SearchMessage::Done])),
            execute: Box::new(|_| Ok(ActionAnswer::KeepOpen)),
            execute_inline: Box::new(|_| Ok(ActionAnswer::KeepOpen)),
            icon_bytes: Box::new(|_| None),
            routes: Vec::new(),
            search_prefixes: Vec::new(),
            declared: Vec::new(),
            missing_views: Vec::new(),
            one_live_session: false,
            views: ViewRecorder::default(),
            state: Mutex::new(State {
                searches: Vec::new(),
                sinks: Vec::new(),
                executed: Vec::new(),
                action_stamps: Vec::new(),
                inline_actions: Vec::new(),
                action_threads: Vec::new(),
                icon_read_threads: Vec::new(),
                routes_asked: 0,
                views_asked: 0,
                refuses_views: true,
            }),
        }
    }
}

// =========================================================
// What a test scripts
// =========================================================

impl FakeLauncher {
    /// Every search answers with the messages `answer` gives for its query.
    #[must_use]
    pub fn answering(
        self,
        answer: impl Fn(&str) -> Vec<SearchMessage> + Send + Sync + 'static,
    ) -> Self {
        Self {
            search: Search::Answered(Box::new(answer)),
            ..self
        }
    }

    /// Every search finds `entries`, from the source "test".
    #[must_use]
    pub fn listing(self, entries: Vec<SourcedEntry>) -> Self {
        self.answering(move |_| vec![results("test", entries.clone()), SearchMessage::Done])
    }

    /// No search answers by itself: the test sends each message.
    #[must_use]
    pub fn holding_searches(self) -> Self {
        Self {
            search: Search::Held,
            ..self
        }
    }

    #[must_use]
    pub fn executing(self, execute: impl Fn(&EntryRef) -> Outcome + Send + Sync + 'static) -> Self {
        Self {
            execute: Box::new(execute),
            ..self
        }
    }

    /// `execute` gets the key of the inline view.
    #[must_use]
    pub fn executing_inline(
        self,
        execute: impl Fn(&str) -> Outcome + Send + Sync + 'static,
    ) -> Self {
        Self {
            execute_inline: Box::new(execute),
            ..self
        }
    }

    #[must_use]
    pub fn reading_icons(
        self,
        read: impl Fn(&EntryIcon) -> Option<IconBytes> + Send + Sync + 'static,
    ) -> Self {
        Self {
            icon_bytes: Box::new(read),
            ..self
        }
    }

    /// `prefix` leads to the view `view` of `gadget`. Of several prefixes
    /// that fit, the longest wins.
    #[must_use]
    pub fn routing(mut self, prefix: &str, gadget: &str, view: &str) -> Self {
        self.routes
            .push((prefix.to_owned(), gid(gadget), view.to_owned()));
        self
    }

    /// `prefix` leads to the search of `gadget`.
    #[must_use]
    pub fn searching_behind(mut self, prefix: &str, gadget: &str) -> Self {
        self.search_prefixes.push((prefix.to_owned(), gid(gadget)));
        self
    }

    /// `view` of `gadget` declares `prefix`, whether or not it leads there.
    #[must_use]
    pub fn declaring(mut self, prefix: &str, gadget: &str, view: &str) -> Self {
        self.declared
            .push((prefix.to_owned(), gid(gadget), view.to_owned()));
        self
    }

    /// Opens the views it is asked for, on [`FakeLauncher::views`].
    #[must_use]
    pub fn opening_views(self) -> Self {
        self.state().refuses_views = false;
        self
    }

    /// No gadget describes a view `view`.
    #[must_use]
    pub fn lacking_view(mut self, view: &str) -> Self {
        self.missing_views.push(view.to_owned());
        self
    }

    /// Refuses an open while a session the launcher has not closed is live,
    /// as the host's lane does (`OpenRefused::AlreadyOpen`).
    #[must_use]
    pub fn with_one_live_session(self) -> Self {
        Self {
            one_live_session: true,
            ..self
        }
    }

    /// Refuses every open from now on, as a gadget that stopped running.
    pub fn refuse_views(&self) {
        self.state().refuses_views = true;
    }
}

/// A batch of `entries` from the gadget `source`.
pub fn results(source: &str, entries: Vec<SourcedEntry>) -> SearchMessage {
    SearchMessage::Results {
        source: ResultSource::Gadget { id: gid(source) },
        entries: hits::answered(entries),
    }
}

// =========================================================
// What a test sends and reads
// =========================================================

impl FakeLauncher {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("no test thread panics while holding the lock")
    }

    /// Sends `message` into the held search the launcher started last.
    pub fn send(&self, message: SearchMessage) {
        let newest = self.state().sinks.len().checked_sub(1);
        self.send_to(newest.expect("a search is running"), message);
    }

    /// Sends `message` into held search number `search`, counted from 0.
    pub fn send_to(&self, search: usize, message: SearchMessage) {
        let sink = Arc::clone(&self.state().sinks[search]);
        sink(message);
    }

    /// Hands `message` to the sink of view session `id`, open or closed.
    pub fn deliver(&self, id: u64, message: ViewMessage) {
        assert!(
            self.views.deliver(SessionId(id), message),
            "the session was opened"
        );
    }

    /// The queries searched since the last call.
    pub fn searches(&self) -> Vec<String> {
        std::mem::take(&mut self.state().searches)
    }

    /// The view calls since the last call.
    pub fn calls(&self) -> Vec<ViewCall> {
        self.views.take_calls()
    }

    /// The rows that ran since the last call, by item and slot.
    pub fn executed(&self) -> Vec<(String, Slot)> {
        std::mem::take(&mut self.state().executed)
    }

    /// The numbers of the interactions that ran the rows since the last
    /// call.
    pub fn action_stamps(&self) -> Vec<u64> {
        std::mem::take(&mut self.state().action_stamps)
    }

    /// The actions of an inline view that ran since the last call, by
    /// owner, key, serial and slot.
    pub fn inline_actions(&self) -> Vec<(String, String, u64, Slot)> {
        std::mem::take(&mut self.state().inline_actions)
    }

    /// The names of the threads that ran actions, in call order.
    pub fn action_threads(&self) -> Vec<Option<String>> {
        self.state().action_threads.clone()
    }

    /// The names of the threads that read icons, in call order.
    pub fn icon_read_threads(&self) -> Vec<Option<String>> {
        self.state().icon_read_threads.clone()
    }

    pub fn icon_reads(&self) -> usize {
        self.state().icon_read_threads.len()
    }

    /// How often the launcher asked where a query goes.
    pub fn routes_asked(&self) -> usize {
        self.state().routes_asked
    }

    /// How many views the launcher asked for, refused ones included.
    pub fn views_asked(&self) -> usize {
        self.state().views_asked
    }
}

/// The controls of a launcher that does nothing when shown, hidden or
/// toggled. A test names the ones it looks at and takes the rest from here.
/// Asking it for its state fails the test.
pub fn idle_control() -> LauncherControl {
    LauncherControl {
        show: |_| {},
        hide: |_| {},
        toggle: |_| {},
        dismiss: |_| {},
        set_query: |_, _| {},
        press_key: |_, _| unreachable!("the test scripts no key"),
        select: |_, _| unreachable!("the test scripts no selection"),
        run: |_, _, _| unreachable!("the test scripts no run"),
        status: |_| unreachable!("the test scripts no status"),
        snapshot: |_| unreachable!("the test scripts no snapshot"),
    }
}

fn thread_name() -> Option<String> {
    std::thread::current().name().map(str::to_owned)
}

// Each call is recorded before its script runs, and no script runs under the
// lock: it may block at a gate or panic.
impl LauncherPort for FakeLauncher {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.state().searches.push(query.clone());
        match &self.search {
            Search::Answered(answer) => answer(&query).into_iter().for_each(sink),
            Search::Held => self.state().sinks.push(Arc::new(sink)),
        }
        SearchHandle::new(|| {})
    }

    fn execute(&self, entry: &EntryRef, slot: Slot, stamp: UserStamp) -> Outcome {
        {
            let mut state = self.state();
            state.executed.push((entry.item.to_string(), slot));
            state.action_stamps.push(stamp.value);
            state.action_threads.push(thread_name());
        }
        (self.execute)(entry)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        _: UserStamp,
    ) -> Outcome {
        {
            let mut state = self.state();
            state
                .inline_actions
                .push((owner.to_string(), key.to_owned(), serial, slot));
            state.action_threads.push(thread_name());
        }
        (self.execute_inline)(key)
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        self.state().icon_read_threads.push(thread_name());
        (self.icon_bytes)(icon)
    }

    fn route(&self, query: &str) -> Route {
        self.state().routes_asked += 1;
        let search = self
            .search_prefixes
            .iter()
            .find(|(prefix, _)| query.starts_with(prefix.as_str()));
        if let Some((prefix, gadget)) = search {
            return Route::Search {
                gadget: gadget.clone(),
                prefix: prefix.clone(),
            };
        }
        self.routes
            .iter()
            .filter(|(prefix, _, _)| query.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _, _)| prefix.len())
            .map_or(Route::Plain, |(prefix, gadget, view)| Route::View {
                gadget: gadget.clone(),
                view: view.clone(),
                prefix: prefix.clone(),
            })
    }

    fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        self.declared
            .iter()
            .find(|(_, owner, name)| owner == gadget && name == view)
            .map(|(prefix, _, _)| prefix.clone())
    }

    fn open_view(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        let refuses = {
            let mut state = self.state();
            state.views_asked += 1;
            state.refuses_views
        };
        if refuses {
            return Err(OpenRefused::Closed);
        }
        if self.missing_views.contains(&request.view) {
            return Err(OpenRefused::NoSuchView(request.view));
        }
        if self.one_live_session && !self.views.open_sessions().is_empty() {
            return Err(OpenRefused::AlreadyOpen);
        }
        Ok(self.views.open(gadget, request, sink))
    }
}
