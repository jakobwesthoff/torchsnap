// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drive one of a gadget's views the way the host does.
//!
//! [`open`] opens a session of a view on a started gadget and returns
//! the handle that sends it events. Every call checks what the host would
//! check: the tree passes the host's check of a view with the host's caps,
//! and every effect is one the host honours for the event that caused it.
//! A test fails when either does not hold, with the reason.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::time::Duration;

use serde_json::Value as Json;
use torchsnap_gadget_ui::excerpt::MAX_EXCERPT_ITEMS;
use torchsnap_gadget_ui::ui::{Primitive, primitives::DivProps};
use torchsnap_gadget_ui::{CallOrigin, Cmd, Effect, OpenRequest, Sub, Surface, View};
use torchsnap_gadget_ui_host::index::{IndexedCollection, index};
use torchsnap_gadget_ui_host::model::Caps;
use torchsnap_gadget_ui_host::{FromWire, Root};
use torchsnap_ui_kit::stops::{Stop, Stops};
use torchsnap_ui_kit::{Slot, path};

use super::driver::{
    Driven, MAX_WAKES, PendingRequest, RequestPick, TestGadget, deliver_as, drive_until_idle,
    fail_on_drops, fail_on_unknown_views, pending_of,
};
use super::pictures::warn_about_blobs;
use super::state;
use crate::Gadget;
use crate::command::{CommandError, CommandResult};
use crate::dark_mode::DarkModeError;
use crate::executor;
use crate::http::{HttpError, HttpResponse};
use crate::images::{ImageError, TransformedImage};
use crate::launchables::{Launchable, LaunchablesError};
use crate::runtime::{self, Entry};
use crate::system_actions::SystemActionError;
use crate::torchsnap::gadget::ui_types as wit;
use crate::views::{self, Answer};
use crate::website_metadata::{Metadata, WebsiteMetadataError};

/// What caused a view call, which decides the effects the host honours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// The user opened the view.
    Open,
    /// The user typed.
    Query,
    /// The user ran an action.
    Action,
    /// The user moved the selection.
    Select,
    /// A timer, a `notify` or a setting change: no user event.
    Background,
    /// The answer to a request that a user event started, within the
    /// stamp's life: the call has no user event of its own, but it carries
    /// the stamp the request inherited.
    Inherited,
}

impl Cause {
    fn name(self) -> &'static str {
        match self {
            Cause::Open => "user open",
            Cause::Query => "query change",
            Cause::Action => "user action",
            Cause::Select => "selection change",
            Cause::Background => "timer, notify or setting change",
            Cause::Inherited => "answer to a request a user event started",
        }
    }

    /// Where a view call with this cause comes from. Opening Settings needs
    /// an answer to what the user typed or ran; a call without a user
    /// event can only show a message or go back.
    fn origin(self) -> CallOrigin {
        match self {
            Cause::Open | Cause::Query | Cause::Action => CallOrigin::ViewAnswering,
            Cause::Select | Cause::Inherited => CallOrigin::ViewUserEvent,
            Cause::Background => CallOrigin::ViewUnstampedUpdate,
        }
    }
}

/// An open session of the view `V`. It holds what the host holds: the
/// last tree, the excerpt it asks of each list or grid and the key it has
/// selected.
pub struct TestSession<V: View> {
    id: u64,
    /// Where the view is shown, which decides the host's checks.
    surface: Surface,
    tree: Primitive<String>,
    /// What the host acts on from the open.
    opened: Vec<Effect>,
    /// The first item and the number of items the host asks of a list or
    /// grid, by its key path; one without an entry gets the first
    /// [`MAX_EXCERPT_ITEMS`], of which the cut keeps what the node budget
    /// holds.
    excerpts: BTreeMap<String, (u32, u32)>,
    /// Where the host's selection rests.
    selected: Option<wit::Selection>,
    /// The image keys and byte counts the last call sent.
    images: Vec<(String, usize)>,
    view: PhantomData<fn() -> V>,
}

/// Open the view `V` on the started gadget, as the user would by typing
/// its prefix or running an action that opens it. `Err` is the text the
/// view's `open` refused with. The fakes stay as they are.
pub fn open<V>(
    _gadget: &TestGadget<V::Context>,
    request: OpenRequest,
) -> Result<TestSession<V>, String>
where
    V: View,
    V::Context: Gadget,
{
    let listed = state::with(|s| s.views.iter().any(|name| name == V::NAME));
    assert!(
        listed,
        "the view {} is not one of the gadget's views: list it in define_gadget!(.., views: [..])",
        V::NAME
    );
    let id = state::with(|s| {
        s.next_session += 1;
        s.next_session
    });
    let surface = request.surface;
    let answer = stamped_call(true, || views::open::<V::Context, V>(id, request, &[]))?;
    let mut session = TestSession {
        id,
        surface,
        tree: Primitive::from(DivProps::default()),
        opened: Vec::new(),
        excerpts: BTreeMap::new(),
        selected: None,
        images: Vec::new(),
        view: PhantomData,
    };
    let opened_without_tree = answer.tree.is_none();
    let (opened, woke_itself) = session.check(Cause::Open, answer);
    session.opened = opened.effects();
    if woke_itself {
        // The tasks the open started need more rounds than a call runs.
        let _ = session.call_with(Cause::Background, Vec::new());
    }
    assert!(
        !opened_without_tree,
        "the view {} opened without a tree",
        V::NAME
    );
    Ok(session)
}

impl<V> TestSession<V>
where
    V: View,
    V::Context: Gadget,
{
    /// The effects of the view's `open` that the host acts on.
    pub fn open_effects(&self) -> &[Effect] {
        &self.opened
    }

    /// The id the host would know the session by.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Type `text` after the view's prefix: a `query-changed` event.
    pub fn query(&mut self, text: &str) -> Cmd<V::Msg> {
        self.call(Cause::Query, wit::Event::QueryChanged(text.to_owned()))
    }

    /// Run the action in `slot` of the actionable keyed `key` as the user
    /// would. Two actionables under one key fail the test: the user could
    /// not tell which one runs. A disabled actionable runs nothing, as on
    /// the host, and the view gets no call.
    pub fn run_slot(&mut self, key: &str, slot: Slot) -> Cmd<V::Msg> {
        let command = {
            let indexed = index(&self.tree);
            let mut keyed = indexed.actionables.iter().filter(|a| a.key == key);
            let Some(actionable) = keyed.next() else {
                panic!("the view shows no actionable with the key {key:?}");
            };
            assert!(
                keyed.next().is_none(),
                "the view shows more than one actionable with the key {key:?}"
            );
            if actionable.disabled {
                return Cmd::none();
            }
            let Some((_, action)) = actionable
                .actions
                .iter()
                .find(|(filled, _)| *filled == slot)
            else {
                panic!("the actionable {key:?} has no {slot:?} action");
            };
            action.command.clone()
        };
        self.call(Cause::Action, wit::Event::Action(command))
    }

    /// Deliver `message` as an action the user ran, without a stop: for
    /// a message the view's own tree does not carry.
    pub fn send(&mut self, message: V::Msg) -> Cmd<V::Msg> {
        let command = crate::data::encode(&message).expect("the message encodes");
        self.call(Cause::Action, wit::Event::Action(command))
    }

    /// The selection came to rest on `key`, or on nothing. The host names
    /// the stop it rests in by its key path: the first stop of the last tree
    /// that holds the key, or without one the stop that takes the search
    /// field's keys. Later calls carry the key as the host's selection in
    /// that stop's list or grid.
    pub fn select(&mut self, key: Option<&str>) -> Cmd<V::Msg> {
        let selection = key.map(|key| wit::Selection {
            stop_key_path: self.stop_for(key),
            key: key.to_owned(),
        });
        self.tell_selection(selection)
    }

    /// The selection came to rest on `key` in the stop at `stop_key_path`,
    /// for a key that more than one stop holds.
    pub fn select_in(&mut self, stop_key_path: &str, key: &str) -> Cmd<V::Msg> {
        self.tell_selection(Some(wit::Selection {
            stop_key_path: stop_key_path.to_owned(),
            key: key.to_owned(),
        }))
    }

    fn tell_selection(&mut self, selection: Option<wit::Selection>) -> Cmd<V::Msg> {
        self.selected = selection.clone();
        self.call(Cause::Select, wit::Event::SelectionChanged(selection))
    }

    /// The key path of the stop a selection of `key` rests in, as the host
    /// finds it in the last tree.
    fn stop_for(&self, key: &str) -> String {
        let walked = Stops::of(&self.tree, "");
        let stops = walked.reachable();
        let holds = |stop: &&Stop| match stop {
            Stop::Group(group) => group.members.iter().any(|member| member.key == key),
            Stop::Collection(collection) => collection.index_of(key).is_some(),
            Stop::Scroller { .. } | Stop::Markdown { .. } => false,
        };
        // The stop that takes the search field's keys: the first marked
        // active, else the first tabgroup or list or grid to choose from.
        let chooses = |stop: &&Stop| match stop {
            Stop::Group(group) => group.tabgroup,
            Stop::Collection(collection) => !collection.reading,
            Stop::Scroller { .. } | Stop::Markdown { .. } => false,
        };
        let marked = |stop: &&Stop| match stop {
            Stop::Group(group) => group.active,
            Stop::Collection(collection) => collection.active,
            Stop::Scroller { .. } | Stop::Markdown { .. } => false,
        };
        let stop = stops
            .iter()
            .find(holds)
            .or_else(|| stops.iter().filter(chooses).find(marked))
            .or_else(|| stops.iter().find(chooses))
            .unwrap_or_else(|| {
                panic!(
                    "the view {} shows no tabgroup, list or grid for a selection of {key:?} to rest in",
                    V::NAME
                )
            });
        path::key_path_of(stop.path(), "")
    }

    /// Scroll the list or grid at `key_path`: the host asks for `count`
    /// items from `start` in a call without events, as it does when the
    /// user scrolls near the edge of what it holds.
    pub fn scroll_to(&mut self, key_path: &str, start: u32, count: u32) -> Cmd<V::Msg> {
        self.excerpts.insert(key_path.to_owned(), (start, count));
        self.call_with(Cause::Background, Vec::new())
    }

    /// The requests the view's tasks started that nothing answered or
    /// cancelled, oldest first.
    pub fn pending(&self) -> Vec<PendingRequest> {
        pending_of(Some(self.id))
    }

    /// The host answers the HTTP request `pick` names among the session's.
    pub fn answer_http(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<HttpResponse, HttpError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_http(self, pick, outcome)
    }

    /// The host answers the command request `pick` names among the session's.
    pub fn answer_command(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<CommandResult, CommandError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_command(self, pick, outcome)
    }

    /// The host answers the website-metadata request `pick` names among
    /// the session's.
    pub fn answer_metadata(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Metadata, WebsiteMetadataError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_metadata(self, pick, outcome)
    }

    /// The user answers the file panel `pick` names among the session's.
    pub fn answer_pick(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Option<super::ChosenFile>, crate::filesystem::PickError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_pick(self, pick, outcome)
    }

    /// The system took on the action `pick` names among the session's, or
    /// reported a failure.
    pub fn answer_system_action(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<(), SystemActionError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_system_action(self, pick, outcome)
    }

    /// The system made the dark mode change `pick` names among the
    /// session's, or reported a failure.
    pub fn answer_dark_mode(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<(), DarkModeError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_dark_mode(self, pick, outcome)
    }

    /// The host listed what `pick` asked for among the session's pending
    /// lists, or reported a failure. The list carries no user action, as in
    /// the host.
    pub fn answer_launchables(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<Vec<Launchable>, LaunchablesError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_launchables(self, pick, outcome)
    }

    /// The host wrote the picture `pick` names among the session's pending
    /// transformations, or reported a failure.
    pub fn answer_transform(
        &mut self,
        pick: impl RequestPick,
        outcome: Result<TransformedImage, ImageError>,
    ) -> Cmd<V::Msg> {
        Driven::answer_transform(self, pick, outcome)
    }

    /// Let `duration` pass on the test's clock: every sleep of the view or
    /// of the gadget scope that runs out within it finishes, earliest
    /// first, and its task runs. Sleeps count as they do in the host:
    /// they carry no stamp.
    pub fn elapse(&mut self, duration: Duration) -> Cmd<V::Msg> {
        Driven::elapse(self, duration)
    }

    /// The call the host makes for a session whose tasks another owner
    /// woke: one without events. Nothing happens when no task of the
    /// session is ready.
    pub fn run_woken(&mut self) -> Cmd<V::Msg> {
        if !executor::has_ready(executor::Owner::Session(self.id)) {
            return Cmd::none();
        }
        self.call_with(Cause::Background, Vec::new())
    }

    /// Fire the view's timer `key`.
    pub fn tick(&mut self, key: &str) -> Cmd<V::Msg> {
        self.call(Cause::Background, wit::Event::Tick(key.to_owned()))
    }

    /// Deliver `message` as a `notify` of this view would.
    pub fn notify(&mut self, message: &V::Msg) -> Cmd<V::Msg> {
        let envelope = serde_json::json!({
            "view": V::NAME,
            "message": serde_json::to_value(message).expect("the message encodes"),
        });
        self.call(Cause::Background, wit::Event::Message(envelope.to_string()))
    }

    /// The gadget's setting `key` changed to `value`.
    pub fn setting(&mut self, key: &str, value: Json) -> Cmd<V::Msg> {
        self.call(
            Cause::Background,
            wit::Event::SettingChanged(wit::SettingChange {
                key: key.to_owned(),
                value: value.to_string(),
            }),
        )
    }

    /// End the session, as Escape or a dismiss does.
    pub fn close(self) {
        views::close::<V::Context, V>(self.id);
    }

    /// The last tree the view sent, as the host took it.
    pub fn tree(&self) -> &Primitive<String> {
        &self.tree
    }

    /// The list or grid at `key_path` in the last tree: its total and the
    /// excerpt it carries.
    pub fn collection(&self, key_path: &str) -> Option<IndexedCollection> {
        index(&self.tree)
            .collections
            .into_iter()
            .find(|collection| collection.key_path == key_path)
    }

    /// The keys and byte counts of the images the last call sent, in the
    /// order sent.
    pub fn images(&self) -> &[(String, usize)] {
        &self.images
    }

    /// The keys of the actionables in the rows and cells of the view's
    /// lists and grids, in tree order: the items the user picks from.
    pub fn item_keys(&self) -> Vec<String> {
        index(&self.tree)
            .actionables
            .iter()
            .filter(|actionable| actionable.item)
            .map(|actionable| actionable.key.to_owned())
            .collect()
    }

    /// The labels of those items, in the same order.
    pub fn item_titles(&self) -> Vec<String> {
        index(&self.tree)
            .actionables
            .iter()
            .filter(|actionable| actionable.item)
            .map(|actionable| actionable.label.as_str().to_owned())
            .collect()
    }

    /// The keys of the actionables the selection steps through, in tree
    /// order: as on the host, a disabled actionable is no stop and no
    /// member of a group, while a disabled row or cell stays selectable.
    pub fn stop_keys(&self) -> Vec<String> {
        index(&self.tree)
            .actionables
            .iter()
            .filter(|actionable| actionable.item || !actionable.disabled)
            .map(|actionable| actionable.key.to_owned())
            .collect()
    }

    /// Every text and markdown source of the view, in tree order.
    pub fn texts(&self) -> Vec<String> {
        super::answer::texts(&self.tree)
    }

    /// The actionables as a screen reader meets them, one line each.
    pub fn outline(&self) -> Vec<String> {
        let labels: Vec<String> = index(&self.tree)
            .actionables
            .iter()
            .map(|actionable| actionable.label.as_str().to_owned())
            .collect();
        let total = labels.len();
        labels
            .into_iter()
            .enumerate()
            .map(|(position, name)| format!("option \"{name}\" {} of {total}", position + 1))
            .collect()
    }

    /// What the view listens to now.
    pub fn subscriptions(&self) -> Vec<Sub<V::Msg>> {
        views::subscriptions_of::<V>(self.id)
            .unwrap_or_else(|| panic!("the session {} is not open", self.id))
    }

    fn call(&mut self, cause: Cause, event: wit::Event) -> Cmd<V::Msg> {
        self.call_with(cause, vec![event])
    }

    /// One call of the session and every call the host would make because
    /// of its answer: while the view's own tasks are still ready, a call
    /// without events follows, which has no stamp.
    fn call_with(&mut self, cause: Cause, events: Vec<wit::Event>) -> Cmd<V::Msg> {
        let mut effects = Vec::new();
        let (mut cause, mut events) = (cause, events);
        for _ in 0..MAX_WAKES {
            let (cmd, woke_itself) = self.call_once(cause, events);
            effects.push(cmd);
            if !woke_itself {
                return Cmd::batch(effects);
            }
            (cause, events) = (Cause::Background, Vec::new());
        }
        panic!(
            "the view {} keeps waking itself: its tasks were still ready after {MAX_WAKES} calls",
            V::NAME
        )
    }

    fn call_once(&mut self, cause: Cause, events: Vec<wit::Event>) -> (Cmd<V::Msg>, bool) {
        // The host asks an excerpt of every list and grid the last tree
        // holds, as the launcher draws each.
        let collections = index(&self.tree)
            .collections
            .iter()
            .map(|collection| {
                let (start, count) = self
                    .excerpts
                    .get(&collection.key_path)
                    .copied()
                    .unwrap_or((0, MAX_EXCERPT_ITEMS));
                wit::CollectionState {
                    key_path: collection.key_path.clone(),
                    start,
                    count,
                    selected: self
                        .selected
                        .as_ref()
                        .filter(|selection| selection.stop_key_path == collection.key_path)
                        .map(|selection| selection.key.clone()),
                    visible: None,
                }
            })
            .collect();
        let state = wit::HostState {
            resend: false,
            collections,
            images_missing: Vec::new(),
        };
        let stamped = !matches!(cause, Cause::Background);
        let answer = stamped_call(stamped, || {
            views::update::<V::Context, V>(self.id, events, &state)
        })
        .unwrap_or_else(|why| panic!("the call did not reach the view: {why}"));
        self.check(cause, answer)
    }

    /// What the host checks of an answer, and the effects it acts on. A
    /// `to_gadget` asks for a gadget-scope call next, which runs the tasks
    /// it started; their effects follow.
    /// Returns the effects the host acts on and whether the call asks to
    /// be called again for its own tasks.
    fn check(&mut self, cause: Cause, answer: Answer) -> (Cmd<V::Msg>, bool) {
        assert!(
            !answer
                .subscriptions
                .iter()
                .any(|entry| matches!(entry, wit::Subscription::Clipboard)),
            "the host drops the subscription of the view {} to the clipboard: a view hears of \
             no copies, the gadget does",
            V::NAME
        );
        self.images = answer
            .images
            .iter()
            .map(|(key, bytes)| (key.clone(), bytes.len()))
            .collect();
        if let Some(wire) = &answer.tree {
            let root = match self.surface {
                Surface::Settings => Root::SettingsView,
                _ => Root::View,
            };
            match Primitive::from_wire(wire, root, &Caps::HOST) {
                Ok(tree) => {
                    self.tree = tree;
                    warn_about_blobs(&self.tree);
                }
                Err(refusal) => panic!(
                    "the host refuses the tree of the view {} ({:?}): {refusal}",
                    V::NAME,
                    refusal.kind
                ),
            }
        }
        for effect in answer.effects.iter() {
            // A settings page has no query, selection or launcher: the host
            // reads every call of the view there as one that may only show
            // a message.
            let origin = match self.surface {
                Surface::Settings => CallOrigin::ViewMessageOnly,
                _ => cause.origin(),
            };
            assert!(
                effect.allowed_from(origin),
                "the host drops the {} effect of the view {} after a {}",
                effect.name(),
                V::NAME,
                cause.name()
            );
        }
        let mut effects = answer.effects;
        if answer.wake_gadget {
            let driven = drive_until_idle::<V::Context>(Entry::Unstamped);
            fail_on_drops(&driven.dropped);
            runtime::end_of_call::<V::Context>();
            effects.extend(driven.effects);
        }
        fail_on_unknown_views(&effects);
        let woke_itself = answer.wake.contains(&self.id);
        (Cmd::from_effects(effects), woke_itself)
    }
}

/// Runs `call` with the requests it starts carrying a user's stamp or not.
fn stamped_call<R>(stamped: bool, call: impl FnOnce() -> R) -> R {
    state::with(|s| s.call_stamped = stamped);
    let result = call();
    state::with(|s| s.call_stamped = false);
    result
}

impl<V> Driven for TestSession<V>
where
    V: View,
    V::Context: Gadget,
{
    type Msg = V::Msg;

    fn session(&self) -> Option<u64> {
        Some(self.id)
    }

    /// Tells the view of a finished request, with the stamp the request
    /// inherited, if it did.
    fn answered(&mut self, id: u64) -> Cmd<V::Msg> {
        let inherited = state::with(|s| s.requests.stamped.contains(&id));
        let cause = if inherited {
            Cause::Inherited
        } else {
            Cause::Background
        };
        self.call(cause, wit::Event::Completed(id))
    }

    /// A task of the view is woken in the view's session; a task of the
    /// gadget scope runs as a call of the gadget, and its effects are the
    /// view's answer.
    fn woken(&mut self, id: u64) -> Cmd<V::Msg> {
        let session_owned = state::with(|s| {
            matches!(
                s.requests.owners.get(&id),
                Some(executor::Owner::Session(_))
            )
        });
        if session_owned {
            self.call(Cause::Background, wit::Event::Completed(id))
        } else {
            Cmd::from_effects(deliver_as::<V::Context>(id, Entry::Unstamped).into_effects())
        }
    }
}

#[cfg(test)]
#[path = "session_cause_tests.rs"]
mod cause_tests;
