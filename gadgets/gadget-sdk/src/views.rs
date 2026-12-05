// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's views: the session map and the loop of one view call.
//!
//! The host mints a session id for each open view and calls `ui.open`
//! once, then `ui.update` with every event that waited, then `ui.close`.
//! Each session keeps its model here, by id, beside the hash of the tree
//! it sent last. One call runs `View::update` once per event, in order,
//! then `View::view` and `View::subscriptions` once, and sends the tree
//! only when it changed.
//!
//! `view` returns the whole list; the call installs the host's window
//! around it (the model crate's `window::scope`), so a long collection
//! carries only the items the host asked for. The image bytes a tree
//! names go out once per session, within the host's budget.
//!
//! The tasks a view's `Cmd` starts belong to its session. They are polled
//! only in calls made for that session, after each event and once for a
//! call without events, until none is ready or the round bound is reached;
//! the message of a finished task reaches the view's `update` as
//! `Event::Msg`. Closing the session drops them, which cancels what they
//! wait on.
//!
//! The view gets the gadget value as its context. A call takes the value
//! out of its cell once and lends it to the view, so a `to_gadget` the
//! view returned runs `Gadget::update` after the view's own call, never
//! inside it.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use serde::Serialize;
use torchsnap_gadget_ui::limits::{IMAGE_BYTES, LIVE_IMAGE_BYTES, TREE_NODES};
use torchsnap_gadget_ui::ui::{self, ImageRef};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_gadget_ui::wire::WireTree;
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, Prop, Value, View, ViewInfo};

use crate::executor::Owner;
use crate::torchsnap::gadget::tree as wit_tree;
use crate::torchsnap::gadget::ui_types as wit;
use crate::{Gadget, GadgetEvent, data, effects, executor, runtime, tree};

/// The views a gadget type defines. `define_gadget!` implements it from
/// the list it is given, and an empty list for a gadget without views.
pub trait GadgetViews {
    fn views() -> Vec<ViewInfo>;
}

// =========================================================
// to_gadget and notify
// =========================================================

/// The kind of the effect that carries a `to_gadget` message inside the
/// SDK. The view loop takes every one out before the effects leave, so
/// the host never sees it.
const TO_GADGET: &str = "torchsnap.sdk.to-gadget";

/// The kind of the effect that carries the reply a view asked for with
/// [`ThenReply::then`]; the loop takes it out like a `to_gadget`.
const TO_GADGET_REPLY: &str = "torchsnap.sdk.to-gadget-reply";

/// How many replies one event of the host may lead to, so a view whose
/// reply asks for a reply again does not hold the call forever.
const MOST_REPLIES: usize = 16;

/// Deliver `message` to `Gadget::update` as `GadgetEvent::Msg`, in the same
/// call. In one view call the order is: the view's `update`, then the
/// gadget's `update` for each `to_gadget` it asked for, then each reply
/// asked for with [`ThenReply::then`] to the view's `update`, and last the
/// view's `view`, so the tree the call sends shows what the gadget did.
/// The gadget-scope `update` shares the view call's time limit, so long
/// work belongs in a task it starts; the host polls such a task in the
/// gadget-scope call that follows.
pub fn to_gadget<G: Gadget, M>(message: G::Msg) -> Cmd<M> {
    match data::encode(&message) {
        Ok(json) => Cmd::extension(TO_GADGET, vec![Prop::new("message", Value::Text(json))]),
        Err(error) => {
            crate::warn!("Dropped a to_gadget message: it does not encode ({error})");
            Cmd::none()
        }
    }
}

/// A reply for the view once its `to_gadget` messages reached the gadget.
pub trait ThenReply<M> {
    /// After the gadget's `update` ran for the `to_gadget` messages of
    /// this command, deliver `reply` to the same view's `update` as
    /// `Event::Msg`, in the same call and before its `view`:
    /// `Self::to_gadget(Delete(key)).then(Reload)` lets the view read
    /// the gadget's value once the delete happened.
    fn then(self, reply: M) -> Cmd<M>;
}

impl<M: Serialize> ThenReply<M> for Cmd<M> {
    fn then(self, reply: M) -> Cmd<M> {
        match data::encode(&reply) {
            Ok(json) => Cmd::batch([
                self,
                Cmd::extension(
                    TO_GADGET_REPLY,
                    vec![Prop::new("message", Value::Text(json))],
                ),
            ]),
            Err(error) => {
                crate::warn!("Dropped the reply of a to_gadget: it does not encode ({error})");
                self
            }
        }
    }
}

/// What the SDK adds to every [`View`] of a gadget.
pub trait ViewExt: View {
    /// [`to_gadget`] for the view's own gadget: `Self::to_gadget(message)`
    /// in a view's `update` delivers `message` to the gadget's `update`.
    fn to_gadget(message: <Self::Context as Gadget>::Msg) -> Cmd<Self::Msg>
    where
        Self::Context: Gadget,
    {
        to_gadget::<Self::Context, Self::Msg>(message)
    }
}

impl<V: View> ViewExt for V {}

/// The envelope a `notify` travels in. The host delivers it to every open
/// session of the gadget, as it does not know the views' types; each
/// session's loop keeps only the envelopes of its own view.
#[derive(Serialize, serde::Deserialize)]
struct Envelope {
    view: String,
    message: serde_json::Value,
}

/// Send `message` to every open session of the view `V`. It arrives as
/// `Event::Msg` in each session's next call. Returns at once.
pub fn notify<V: View>(message: &V::Msg) {
    let envelope = serde_json::to_value(message)
        .map(|message| Envelope {
            view: V::NAME.to_owned(),
            message,
        })
        .and_then(|envelope| serde_json::to_string(&envelope));
    match envelope {
        Ok(text) => crate::ui_host_import::notify(None, &text),
        Err(error) => crate::warn!(
            view = V::NAME;
            "Dropped a notify for the view {}: its message does not encode ({error})",
            V::NAME
        ),
    }
}

// =========================================================
// The session map
// =========================================================

struct Session {
    view: &'static str,
    model: Box<dyn Any>,
    /// The hash of the tree the host holds, so an unchanged tree is not
    /// sent again.
    last_hash: Option<u64>,
    /// The launcher's text after the prefix, as the last event said.
    query: String,
    /// The image bytes the host holds for the session.
    sent: SentImages,
    /// What the view's long matcher list found under the query.
    filter_memo: window::FilterMemo,
}

/// The image keys whose bytes the host holds for a session, with their
/// lengths, and whether an image the user sees waits for room.
#[derive(Default)]
struct SentImages {
    lengths: HashMap<String, usize>,
    /// A visible image did not fit the live budget at the last tree. Its
    /// wait is recorded when it starts, not again at every tree while it
    /// lasts.
    visible_waiting: bool,
}

thread_local! {
    static SESSIONS: RefCell<HashMap<u64, Session>> = RefCell::new(HashMap::new());
}

/// The name of the view session `id` shows, when it is open.
pub fn session_view(id: u64) -> Option<&'static str> {
    SESSIONS.with(|sessions| sessions.borrow().get(&id).map(|session| session.view))
}

/// The subscriptions of session `id` of the view `V` now.
#[cfg(feature = "testing")]
pub(crate) fn subscriptions_of<V: View>(id: u64) -> Option<torchsnap_gadget_ui::Sub<V::Msg>> {
    SESSIONS.with(|sessions| {
        let sessions = sessions.borrow();
        let model = sessions.get(&id)?.model.downcast_ref::<V>()?;
        Some(model.subscriptions())
    })
}

/// How many sessions are open on this thread.
#[cfg(test)]
pub(crate) fn open_sessions() -> usize {
    SESSIONS.with(|sessions| sessions.borrow().len())
}

/// Forget every session, for a gadget that stops or a test that starts
/// over.
pub(crate) fn forget_sessions() {
    SESSIONS.with(|sessions| sessions.borrow_mut().clear());
}

// =========================================================
// One view call
// =========================================================

/// What one view call answers, in the SDK's own types.
#[derive(Debug, Default)]
pub(crate) struct Answer {
    /// `None` when the tree equals the one the host holds.
    pub(crate) tree: Option<WireTree>,
    /// One group per command the view put together.
    pub(crate) effects: Vec<Vec<Effect>>,
    pub(crate) subscriptions: Vec<wit::Subscription>,
    /// A `to_gadget` ran, so the host calls `gadget-events.update` next:
    /// that call polls the tasks it started and reports the gadget's
    /// subscriptions.
    pub(crate) wake_gadget: bool,
    /// Other sessions whose tasks this call woke, and the session itself
    /// when its tasks are still ready after the call's rounds.
    pub(crate) wake: Vec<u64>,
    /// Image bytes the host does not hold yet, by key.
    pub(crate) images: Vec<(String, Arc<[u8]>)>,
    /// The tree holds a long list built outside the view's window.
    pub(crate) unscoped: bool,
}

impl Answer {
    fn into_wit(self) -> wit::ViewUpdate {
        wit::ViewUpdate {
            render: self.tree.map(tree::to_wit),
            images: self
                .images
                .into_iter()
                .map(|(key, bytes)| wit_tree::ImageBytes {
                    key,
                    bytes: bytes.to_vec(),
                })
                .collect(),
            effects: effects::encode_effects(self.effects),
            subscriptions: self.subscriptions,
            wake: self.wake,
            wake_gadget: self.wake_gadget,
            props: Vec::new(),
        }
    }
}

/// What a view's `Cmd` leaves for the host once the loop took out the
/// `to_gadget` messages and the tasks.
struct Split<M> {
    effects: Vec<Vec<Effect>>,
    to_gadget: Vec<String>,
    /// The view's own messages for after the `to_gadget` ones, as JSON.
    replies: Vec<String>,
    _message: std::marker::PhantomData<fn() -> M>,
}

fn split<M>(cmd: Cmd<M>) -> Split<M> {
    let (all, _tasks) = cmd.into_parts();
    let mut effects = Vec::new();
    let mut to_gadget = Vec::new();
    let mut replies = Vec::new();
    let messages = |args: Vec<Prop>| {
        args.into_iter().filter_map(|prop| match prop.value {
            Value::Text(json) if prop.name == "message" => Some(json),
            _ => None,
        })
    };
    for command in all {
        let mut kept = Vec::new();
        for effect in command {
            match effect {
                Effect::Extension { kind, args } if kind == TO_GADGET => {
                    to_gadget.extend(messages(args));
                }
                Effect::Extension { kind, args } if kind == TO_GADGET_REPLY => {
                    replies.extend(messages(args));
                }
                other => kept.push(other),
            }
        }
        // A command that was only a message to the gadget leaves no group.
        if !kept.is_empty() {
            effects.push(kept);
        }
    }
    Split {
        effects,
        to_gadget,
        replies,
        _message: std::marker::PhantomData,
    }
}

/// Run the view's effects and its `to_gadget` messages into `answer`. The
/// gadget's `update` for a `to_gadget` runs here, after the view's call,
/// and its effects follow the view's. Its tasks are gadget-scope tasks:
/// they are started here and polled in the gadget-scope call the answer
/// asks for. Returns the replies the view asked for, as JSON, for its
/// `update` once the gadget's ran.
fn absorb<G: Gadget, M: 'static>(
    gadget: &mut G,
    view: &'static str,
    session: u64,
    mut cmd: Cmd<M>,
    answer: &mut Answer,
) -> Vec<String> {
    // The view's own tasks belong to its session: they start now, and the
    // session's drive loop polls them.
    executor::spawn_tasks::<M>(Owner::Session(session), cmd.take_tasks());
    let split = split(cmd);
    answer.effects.extend(split.effects);
    for json in split.to_gadget {
        let message = match data::decode::<G::Msg>(&json) {
            Ok(message) => message,
            Err(error) => {
                crate::warn!("Dropped a to_gadget message of the view {view}: {error}");
                continue;
            }
        };
        let mut cmd = gadget.update(GadgetEvent::Msg(message));
        executor::spawn_tasks::<G::Msg>(Owner::Gadget, cmd.take_tasks());
        answer.effects.extend(cmd.into_effects());
        answer.wake_gadget = true;
    }
    split.replies
}

/// Run `cmd` of the view `V` into `answer`, and deliver each reply it
/// asked for to the view's `update` once the gadget's ran, with what that
/// asks for in turn, up to [`MOST_REPLIES`].
fn absorb_view<G, V>(
    gadget: &mut G,
    model: &mut V,
    session: u64,
    cmd: Cmd<V::Msg>,
    answer: &mut Answer,
) where
    G: Gadget,
    V: View<Context = G>,
{
    let mut replies: std::collections::VecDeque<String> =
        absorb(gadget, V::NAME, session, cmd, answer).into();
    let mut delivered = 0;
    while let Some(json) = replies.pop_front() {
        if delivered == MOST_REPLIES {
            crate::warn!(
                view = V::NAME;
                "Dropped the replies of the view {} after {MOST_REPLIES}: each asked for another",
                V::NAME
            );
            break;
        }
        delivered += 1;
        let reply = match data::decode::<V::Msg>(&json) {
            Ok(reply) => reply,
            Err(error) => {
                crate::warn!(view = V::NAME; "Dropped a reply of the view {}: {error}", V::NAME);
                continue;
            }
        };
        let cmd = model.update(&*gadget, Event::Msg(reply));
        replies.extend(absorb(gadget, V::NAME, session, cmd, answer));
    }
}

/// Run the tasks of session `id` that are ready, and feed the message of
/// each finished one to the view's `update` as `Event::Msg`, with what that
/// asks for in turn, until none is ready or the round bound is reached.
/// Returns whether any message reached the view.
fn drive_session<G, V>(gadget: &mut G, model: &mut V, id: u64, answer: &mut Answer) -> bool
where
    G: Gadget,
    V: View<Context = G>,
{
    let mut reached = false;
    executor::run(Owner::Session(id), |output| {
        // A `Cmd::run` task ends without a message.
        let Some(output) = output else { return };
        let message = *output
            .downcast::<V::Msg>()
            .expect("the tasks of a view produce its message type");
        reached = true;
        let cmd = model.update(&*gadget, Event::Msg(message));
        absorb_view(gadget, model, id, cmd, answer);
    });
    reached
}

/// Fill what the call tells the host about other tasks: the sessions it
/// woke, itself when its own tasks are still ready, and the gadget scope.
fn report_wakes(id: u64, answer: &mut Answer) {
    let (mut sessions, gadget_woken) = executor::woken(Owner::Session(id));
    if executor::has_ready(Owner::Session(id)) {
        sessions.push(id);
        sessions.sort_unstable();
    }
    answer.wake = sessions;
    answer.wake_gadget |= gadget_woken;
}

/// What the host asked of one call besides its events.
struct Ask {
    window: WindowRequest,
    /// The host refused the last tree, so the tree goes out again and
    /// every image it names with it.
    resend: bool,
    /// The items the launcher shows, whose images go out first.
    visible: Option<Range<u32>>,
    /// Image keys whose bytes reached the host and were dropped there.
    missing: Vec<String>,
}

/// Build the tree and the subscriptions of the model, decide whether the
/// tree goes out, and pick the image bytes that go with it.
fn render<V: View>(
    model: &V,
    last_hash: &mut Option<u64>,
    sent: &mut SentImages,
    filter_memo: &mut window::FilterMemo,
    ask: Ask,
    answer: &mut Answer,
) {
    answer.subscriptions = effects::encode_subscriptions(model.subscriptions());
    let mut build = |window: WindowRequest| {
        let node = window::scope_with_memo(window, filter_memo, || model.view());
        let tree = node.encode_with(data::encode);
        (node, tree)
    };
    // A message that does not encode is a bug of the view's message type.
    // The host then keeps the tree it shows.
    let fail = |error: torchsnap_gadget_ui::EncodeError| {
        crate::warn!(view = V::NAME; "The tree of the view {} is not sent: {error}", V::NAME);
    };
    let (mut node, tree) = build(ask.window.clone());
    let mut tree = match tree {
        Ok(tree) => tree,
        Err(error) => return fail(error),
    };

    // The window keeps its own items under 1 000 nodes, but the rest of
    // the tree can take the whole tree past the host's cap. The view then
    // runs once more with a window that fits beside the rest.
    if tree.nodes.len() > TREE_NODES {
        let other = tree.nodes.len() - tree.item_nodes();
        let budget = TREE_NODES
            .saturating_sub(other)
            .min(window::WINDOW_NODES as usize) as u32;
        crate::warn!(
            view = V::NAME;
            "The tree of the view {} has {} nodes, over the {TREE_NODES} the host takes; the SDK ran the view again with a window of at most {budget} nodes",
            V::NAME,
            tree.nodes.len()
        );
        let (again, retried) = build(WindowRequest {
            node_budget: budget,
            ..ask.window.clone()
        });
        tree = match retried {
            Ok(tree) => tree,
            Err(error) => return fail(error),
        };
        node = again;
    }

    // A list built before `view` ran, in `update` for one, never saw the
    // host's window and shows its first items wherever the user scrolls.
    if window::built_outside_scope(&node) {
        crate::warn!(
            view = V::NAME;
            "The view {} built a long list outside its view: it shows the list's first items whatever the launcher asks for; turn the list into a node inside view()",
            V::NAME
        );
        answer.unscoped = true;
    }

    send_images::<V>(&node, sent, &ask, answer);
    let hash = tree.fingerprint();
    if ask.resend || *last_hash != Some(hash) {
        *last_hash = Some(hash);
        answer.tree = Some(tree);
    }
}

/// Put the bytes of the images `node` names that the host does not hold
/// into `answer`, while every key the tree names stays within the host's
/// live budget. Visible items go first, then the margin below them, then
/// the margin above. A key that does not fit stays unsent and shows the
/// placeholder until a later call has room.
fn send_images<V: View>(
    node: &ui::Node<V::Msg>,
    images: &mut SentImages,
    ask: &Ask,
    answer: &mut Answer,
) {
    let sent = &mut images.lengths;
    if ask.resend {
        sent.clear();
    }
    for key in &ask.missing {
        sent.remove(key);
    }
    let mut uses = ui::image_uses(node);
    let named: HashSet<&str> = uses
        .iter()
        .filter_map(|used| used.source.key_ref())
        .collect();
    sent.retain(|key, _| named.contains(key.as_str()));

    // Images outside the collection show beside the visible items, so they
    // share the first place with them.
    let order = |item: Option<u32>| -> (u8, u32) {
        match (item, &ask.visible) {
            (None, _) => (0, 0),
            (Some(index), None) => (0, index),
            (Some(index), Some(visible)) if visible.contains(&index) => (0, index - visible.start),
            (Some(index), Some(visible)) if index >= visible.end => (1, index - visible.end),
            (Some(index), Some(visible)) => (2, visible.start - index),
        }
    };
    uses.sort_by_key(|used| order(used.item));

    let mut live: usize = sent.values().sum();
    let mut too_large = HashSet::new();
    // Images below or above the visible items wait while a gallery
    // scrolls, which is how the budget is meant to work; one the user sees
    // that waits shows a placeholder, and that is worth a record.
    let mut visible_waiting: Vec<String> = Vec::new();
    for used in uses {
        let ImageRef::Bytes { key, bytes } = used.source else {
            continue;
        };
        if sent.contains_key(key.as_str()) {
            continue;
        }
        if bytes.len() as u64 > IMAGE_BYTES {
            if too_large.insert(key.as_str()) {
                crate::warn!(
                    view = V::NAME;
                    "The image {key:?} of the view {} has {} bytes, over the 8 MiB the host takes; it is not sent",
                    V::NAME,
                    bytes.len()
                );
            }
            continue;
        }
        if (live + bytes.len()) as u64 > LIVE_IMAGE_BYTES {
            if order(used.item).0 == 0 && !visible_waiting.contains(key) {
                visible_waiting.push(key.clone());
            }
            continue;
        }
        live += bytes.len();
        sent.insert(key.clone(), bytes.len());
        answer.images.push((key.clone(), bytes.clone()));
    }
    if let Some(first) = visible_waiting.first()
        && !images.visible_waiting
    {
        let count = visible_waiting.len();
        let (images_word, wait_word) = if count == 1 {
            ("image", "waits")
        } else {
            ("images", "wait")
        };
        crate::warn!(
            view = V::NAME;
            "{count} {images_word} of the view {} {wait_word} for room in the {} MiB of image bytes the host holds for a view; the first is {first:?}",
            V::NAME,
            LIVE_IMAGE_BYTES / (1024 * 1024)
        );
    }
    images.visible_waiting = !visible_waiting.is_empty();
}

/// The window an open asks for: the first items, or the ones around the
/// key the host remembered for this view.
/// The window an open asks for: the one the host wants first, centred
/// on the key it remembered for the view, or the first items.
fn open_ask(query: &str, collection: Option<&wit::CollectionState>, select: Option<String>) -> Ask {
    let defaults = WindowRequest::default();
    Ask {
        window: WindowRequest {
            start: collection.map_or(defaults.start, |collection| collection.start),
            count: collection.map_or(defaults.count, |collection| collection.count),
            selected: collection.and_then(|collection| collection.selected.clone()),
            select,
            opening: true,
            query: query.to_owned(),
            ..defaults
        },
        resend: false,
        visible: None,
        missing: Vec::new(),
    }
}

/// The window an update asks for, from the host state.
fn update_ask(
    state: &wit::HostState,
    query: &str,
    query_changed: bool,
    select: Option<String>,
) -> Ask {
    let defaults = WindowRequest::default();
    let collection = state.collection.as_ref();
    let visible = collection.and_then(|collection| {
        let start = int_prop(&collection.props, "visible-start")?;
        let count = int_prop(&collection.props, "visible-count")?;
        Some(start..start.saturating_add(count))
    });
    Ask {
        window: WindowRequest {
            start: collection.map_or(defaults.start, |collection| collection.start),
            count: collection.map_or(defaults.count, |collection| collection.count),
            selected: collection.and_then(|collection| collection.selected.clone()),
            select,
            query_changed,
            query: query.to_owned(),
            ..defaults
        },
        resend: state.resend,
        visible,
        missing: texts_prop(&state.props, "images-missing"),
    }
}

/// The key of the last `select` effect a call's commands asked for.
fn selected_by(commands: &[Vec<Effect>]) -> Option<String> {
    // A command the host drops whole selects nothing.
    commands
        .iter()
        .filter(|command| {
            command
                .iter()
                .all(|effect| effect.required_extension().is_none())
        })
        .flatten()
        .rev()
        .find_map(|effect| match effect {
            Effect::Select(key) => Some(key.clone()),
            _ => None,
        })
}

fn int_prop(props: &[wit_tree::Prop], name: &str) -> Option<u32> {
    props.iter().find_map(|prop| match prop.value {
        wit_tree::Value::Int(value) if prop.name == name => u32::try_from(value).ok(),
        _ => None,
    })
}

fn texts_prop(props: &[wit_tree::Prop], name: &str) -> Vec<String> {
    props
        .iter()
        .find_map(|prop| match &prop.value {
            wit_tree::Value::Texts(texts) if prop.name == name => Some(texts.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Open session `id` of the view `V`. `remembered` is the key the host
/// kept selected for this view when the view stack left it.
pub(crate) fn open<G, V>(
    id: u64,
    request: OpenRequest,
    collection: Option<&wit::CollectionState>,
) -> Result<Answer, String>
where
    G: Gadget,
    V: View<Context = G>,
{
    if session_view(id).is_some() {
        return Err(format!("the session {id} is open already"));
    }
    let answer = runtime::with_gadget::<G, _>(|gadget| {
        let query = request.query.clone();
        let (mut model, cmd) = V::open(&*gadget, request)?;
        let mut answer = Answer::default();
        absorb_view(gadget, &mut model, id, cmd, &mut answer);
        drive_session::<G, V>(gadget, &mut model, id, &mut answer);
        let mut session = Session {
            view: V::NAME,
            model: Box::new(()),
            last_hash: None,
            query,
            sent: SentImages::default(),
            filter_memo: window::FilterMemo::default(),
        };
        let ask = open_ask(&session.query, collection, selected_by(&answer.effects));
        render(
            &model,
            &mut session.last_hash,
            &mut session.sent,
            &mut session.filter_memo,
            ask,
            &mut answer,
        );
        report_wakes(id, &mut answer);
        session.model = Box::new(model);
        SESSIONS.with(|sessions| {
            sessions.borrow_mut().insert(id, session);
        });
        Ok(answer)
    })
    .map_err(|why| why.to_string())?;
    runtime::end_of_call::<G>();
    answer
}

/// One event of the host as the view's event, or `None` for one this
/// view does not take.
fn event<V: View>(model: &V, event: wit::Event) -> Option<Event<V::Msg>> {
    Some(match event {
        wit::Event::QueryChanged(query) => Event::Query(query),
        wit::Event::SelectionChanged(stop) => Event::Selected { stop },
        wit::Event::Action(command) => match data::decode::<V::Msg>(&command) {
            Ok(message) => Event::Msg(message),
            Err(error) => {
                crate::warn!(view = V::NAME; "Dropped an action of the view {}: {error}", V::NAME);
                return None;
            }
        },
        wit::Event::Tick(key) => {
            let message = model
                .subscriptions()
                .into_entries()
                .into_iter()
                .find_map(|entry| match entry {
                    torchsnap_gadget_ui::SubEntry::Every(timer) if timer.key() == key => {
                        Some(timer.message())
                    }
                    _ => None,
                });
            // The timer left the subscriptions while its tick waited.
            Event::Msg(message?)
        }
        wit::Event::SettingChanged(change) => match serde_json::from_str(&change.value) {
            Ok(value) => Event::SettingChanged {
                key: change.key,
                value,
            },
            Err(error) => {
                crate::warn!(
                    "Dropped the change of setting `{}` for the view {}: its value is not JSON ({error})",
                    change.key,
                    V::NAME
                );
                return None;
            }
        },
        wit::Event::Message(text) => {
            let envelope: Envelope = match serde_json::from_str(&text) {
                Ok(envelope) => envelope,
                Err(error) => {
                    crate::warn!("Dropped a notify for the view {}: {error}", V::NAME);
                    return None;
                }
            };
            // A notify for another view of the gadget reaches this session
            // too, since the host does not know the views' types.
            if envelope.view != V::NAME {
                return None;
            }
            match serde_json::from_value(envelope.message) {
                Ok(message) => Event::Msg(message),
                Err(error) => {
                    crate::warn!("Dropped a notify for the view {}: {error}", V::NAME);
                    return None;
                }
            }
        }
        // The executor takes the outcome and wakes the task that waits on
        // it; the view's `update` hears what the task returns, not this.
        wit::Event::Completed(request) => {
            crate::executor::deliver(request);
            return None;
        }
        wit::Event::Extension(extension) => {
            let kind = extension.kind;
            crate::warn!(kind = kind.as_str(); "Dropped the view event of kind `{kind}`: this SDK does not know it");
            return None;
        }
    })
}

/// Run every event of session `id` through `View::update`, then render
/// the window `state` asks for.
pub(crate) fn update<G, V>(
    id: u64,
    events: Vec<wit::Event>,
    state: &wit::HostState,
) -> Result<Answer, String>
where
    G: Gadget,
    V: View<Context = G>,
{
    // The model leaves the map for the call, so a panic in the view's code
    // leaves no half-updated entry behind and a nested call finds none.
    let Some(mut session) = SESSIONS.with(|sessions| sessions.borrow_mut().remove(&id)) else {
        return Err(format!("no session {id} is open"));
    };
    let answer = runtime::with_gadget::<G, _>(|gadget| {
        let model = session
            .model
            .downcast_mut::<V>()
            .expect("a session holds the model of its own view");
        let mut answer = Answer::default();
        let mut query_changed = false;
        let mut reached_view = false;
        let had_events = !events.is_empty();
        for wit_event in events {
            if let wit::Event::QueryChanged(query) = &wit_event {
                session.query.clone_from(query);
                query_changed = true;
            }
            if let Some(event) = event(&*model, wit_event) {
                reached_view = true;
                let cmd = model.update(&*gadget, event);
                absorb_view(gadget, model, id, cmd, &mut answer);
            }
            // A `completed` resumes its task here, and the task's message
            // reaches the view before the next event does.
            reached_view |= drive_session::<G, V>(gadget, model, id, &mut answer);
        }
        // A call without events is how tasks that were woken from outside
        // get their turn.
        if !had_events {
            reached_view |= drive_session::<G, V>(gadget, model, id, &mut answer);
        }
        session.filter_memo.set_view_unchanged(!reached_view);
        let select = selected_by(&answer.effects);
        let ask = update_ask(state, &session.query, query_changed, select);
        render(
            &*model,
            &mut session.last_hash,
            &mut session.sent,
            &mut session.filter_memo,
            ask,
            &mut answer,
        );
        report_wakes(id, &mut answer);
        answer
    })
    .map_err(|why| why.to_string());
    SESSIONS.with(|sessions| sessions.borrow_mut().insert(id, session));
    runtime::end_of_call::<G>();
    answer
}

/// End session `id` and give its model to `View::close`.
pub(crate) fn close<G, V>(id: u64)
where
    G: Gadget,
    V: View<Context = G>,
{
    // The session's tasks go first, and with them what they wait on: the
    // author's `close` finds none of them running.
    executor::drop_owner(Owner::Session(id));
    let Some(session) = SESSIONS.with(|sessions| sessions.borrow_mut().remove(&id)) else {
        return;
    };
    let Ok(model) = session.model.downcast::<V>() else {
        return;
    };
    if let Err(why) = runtime::with_gadget::<G, _>(|gadget| model.close(&*gadget)) {
        crate::warn!(view = V::NAME; "The view {} closed without its gadget: {why}", V::NAME);
        return;
    }
    runtime::end_of_call::<G>();
}

// =========================================================
// The `ui` export
// =========================================================

/// `ui.describe`: every view of `G`.
pub fn describe<G: GadgetViews>() -> Vec<wit::ViewInfo> {
    G::views()
        .into_iter()
        .map(|info| wit::ViewInfo {
            name: info.name,
            title: info.title,
            prefix: info.prefix,
            record_frecency: info.record_frecency,
            props: Vec::new(),
        })
        .collect()
}

/// `ui.open` for the view `V`.
pub fn open_export<G, V>(id: u64, request: wit::OpenRequest) -> Result<wit::ViewUpdate, String>
where
    G: Gadget,
    V: View<Context = G>,
{
    let collection = request.collection;
    let mut open_request = OpenRequest::new(request.query);
    if let Some(argument) = request.argument {
        open_request = open_request.with_argument(argument);
    }
    open::<G, V>(id, open_request, collection.as_ref()).map(Answer::into_wit)
}

/// `ui.update` for a session of the view `V`.
pub fn update_export<G, V>(
    id: u64,
    events: Vec<wit::Event>,
    state: wit::HostState,
) -> Result<wit::ViewUpdate, String>
where
    G: Gadget,
    V: View<Context = G>,
{
    update::<G, V>(id, events, &state).map(Answer::into_wit)
}

/// `ui.close` for a session of the view `V`.
pub fn close_export<G, V>(id: u64)
where
    G: Gadget,
    V: View<Context = G>,
{
    close::<G, V>(id);
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "views_window_tests.rs"]
mod window_tests;
