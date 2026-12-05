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
//! The view gets the gadget value as its context. A call takes the value
//! out of its cell once and lends it to the view, so a `to_gadget` the
//! view returned runs `Gadget::update` after the view's own call, never
//! inside it.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;
use torchsnap_gadget_ui::wire::WireTree;
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, Prop, Value, View, ViewInfo};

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

/// Deliver `message` to `Gadget::update` as `GadgetEvent::Msg`, in the same
/// call, after the view's own `update`. The gadget-scope `update` shares
/// the view call's time limit, so long work belongs in a task it starts;
/// the host polls such a task in the gadget-scope call that follows.
pub fn to_gadget<G: Gadget, M>(message: G::Msg) -> Cmd<M> {
    match data::encode(&message) {
        Ok(json) => Cmd::extension(TO_GADGET, vec![Prop::new("message", Value::Text(json))]),
        Err(error) => {
            crate::warn!("Dropped a to_gadget message: it does not encode ({error})");
            Cmd::none()
        }
    }
}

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
    pub(crate) effects: Vec<Effect>,
    pub(crate) subscriptions: Vec<wit::Subscription>,
    /// A `to_gadget` ran, so the host calls `gadget-events.update` next:
    /// that call polls the tasks it started and reports the gadget's
    /// subscriptions.
    pub(crate) wake_gadget: bool,
    /// The keys of tasks the view asked for, which the SDK dropped.
    pub(crate) dropped_tasks: Vec<String>,
}

impl Answer {
    fn into_wit(self) -> wit::ViewUpdate {
        wit::ViewUpdate {
            render: self.tree.map(tree::to_wit),
            images: Vec::new(),
            effects: effects::encode_effects(self.effects),
            subscriptions: self.subscriptions,
            wake: Vec::new(),
            wake_gadget: self.wake_gadget,
            props: Vec::new(),
        }
    }
}

/// The hash of a table, over everything the host reads of it.
fn tree_hash(tree: &WireTree) -> u64 {
    fn value(hasher: &mut DefaultHasher, value: &Value) {
        std::mem::discriminant(value).hash(hasher);
        match value {
            Value::Text(text) => text.hash(hasher),
            Value::Int(int) => int.hash(hasher),
            Value::Float(float) => float.to_bits().hash(hasher),
            Value::Flag(flag) => flag.hash(hasher),
            Value::Nodes(nodes) => nodes.hash(hasher),
            Value::Texts(texts) => texts.hash(hasher),
            Value::Ints(ints) => ints.hash(hasher),
            Value::Floats(floats) => {
                for float in floats {
                    float.to_bits().hash(hasher);
                }
            }
            Value::Data(data) => data.hash(hasher),
        }
    }
    let mut hasher = DefaultHasher::new();
    tree.root.hash(&mut hasher);
    for prop in &tree.props {
        prop.name.hash(&mut hasher);
        value(&mut hasher, &prop.value);
    }
    for node in &tree.nodes {
        node.kind.hash(&mut hasher);
        node.key.hash(&mut hasher);
        node.children.hash(&mut hasher);
        for prop in &node.props {
            prop.name.hash(&mut hasher);
            value(&mut hasher, &prop.value);
        }
    }
    hasher.finish()
}

/// What a view's `Cmd` leaves for the host once the loop took out the
/// `to_gadget` messages and the tasks.
struct Split<M> {
    effects: Vec<Effect>,
    to_gadget: Vec<String>,
    tasks: Vec<String>,
    _message: std::marker::PhantomData<fn() -> M>,
}

fn split<M>(cmd: Cmd<M>) -> Split<M> {
    let (all, tasks) = cmd.into_parts();
    let mut effects = Vec::new();
    let mut to_gadget = Vec::new();
    for effect in all {
        match effect {
            Effect::Extension { kind, args } if kind == TO_GADGET => {
                to_gadget.extend(args.into_iter().filter_map(|prop| match prop.value {
                    Value::Text(json) if prop.name == "message" => Some(json),
                    _ => None,
                }));
            }
            other => effects.push(other),
        }
    }
    Split {
        effects,
        to_gadget,
        tasks: tasks.into_iter().map(|task| task.key).collect(),
        _message: std::marker::PhantomData,
    }
}

/// Run the view's effects and its `to_gadget` messages into `answer`. The
/// gadget's `update` for a `to_gadget` runs here, after the view's call,
/// and its effects follow the view's. Its tasks are gadget-scope tasks:
/// they are started here and polled in the gadget-scope call the answer
/// asks for.
fn absorb<G: Gadget, M>(gadget: &mut G, view: &'static str, cmd: Cmd<M>, answer: &mut Answer) {
    let split = split(cmd);
    answer.effects.extend(split.effects);
    if !split.tasks.is_empty() {
        // TODO: run a view's own tasks; until sessions own requests, a
        // view can only start work through `to_gadget`.
        crate::warn!(
            view = view;
            "Dropped the tasks {:?} of the view {view}: a view cannot run tasks, start them in the gadget through to_gadget",
            split.tasks
        );
        answer.dropped_tasks.extend(split.tasks);
    }
    for json in split.to_gadget {
        let message = match data::decode::<G::Msg>(&json) {
            Ok(message) => message,
            Err(error) => {
                crate::warn!("Dropped a to_gadget message of the view {view}: {error}");
                continue;
            }
        };
        let mut cmd = gadget.update(GadgetEvent::Msg(message));
        executor::spawn_tasks::<G::Msg>(cmd.take_tasks());
        answer.effects.extend(cmd.into_effects());
        answer.wake_gadget = true;
    }
}

/// Build the tree and the subscriptions of the model, and decide whether
/// the tree goes out.
fn render<V: View>(model: &V, last_hash: &mut Option<u64>, resend: bool, answer: &mut Answer) {
    answer.subscriptions = effects::encode_subscriptions(model.subscriptions());
    // A message that does not encode is a bug of the view's message type.
    // The host then keeps the tree it shows.
    let tree = match model.view().encode_with(data::encode) {
        Ok(tree) => tree,
        Err(error) => {
            crate::warn!(view = V::NAME; "The tree of the view {} is not sent: {error}", V::NAME);
            return;
        }
    };
    let hash = tree_hash(&tree);
    if resend || *last_hash != Some(hash) {
        *last_hash = Some(hash);
        answer.tree = Some(tree);
    }
}

/// Open session `id` of the view `V`.
pub(crate) fn open<G, V>(id: u64, request: OpenRequest) -> Result<Answer, String>
where
    G: Gadget,
    V: View<Context = G>,
{
    if session_view(id).is_some() {
        return Err(format!("the session {id} is open already"));
    }
    let answer = runtime::with_gadget::<G, _>(|gadget| {
        let (model, cmd) = V::open(&*gadget, request)?;
        let mut answer = Answer::default();
        absorb(gadget, V::NAME, cmd, &mut answer);
        let mut last_hash = None;
        render(&model, &mut last_hash, false, &mut answer);
        SESSIONS.with(|sessions| {
            sessions.borrow_mut().insert(
                id,
                Session {
                    view: V::NAME,
                    model: Box::new(model),
                    last_hash,
                },
            );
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
        wit::Event::SelectionChanged(item) => Event::Selected { item },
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
        wit::Event::Extension(extension) => {
            let kind = extension.kind;
            crate::warn!(kind = kind.as_str(); "Dropped the view event of kind `{kind}`: this SDK does not know it");
            return None;
        }
    })
}

/// Run every event of session `id` through `View::update`, then render.
pub(crate) fn update<G, V>(id: u64, events: Vec<wit::Event>, resend: bool) -> Result<Answer, String>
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
        for wit_event in events {
            let Some(event) = event(&*model, wit_event) else {
                continue;
            };
            let cmd = model.update(&*gadget, event);
            absorb(gadget, V::NAME, cmd, &mut answer);
        }
        render(&*model, &mut session.last_hash, resend, &mut answer);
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
    let mut open_request = OpenRequest::new(request.query);
    if let Some(argument) = request.argument {
        open_request = open_request.with_argument(argument);
    }
    open::<G, V>(id, open_request).map(Answer::into_wit)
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
    update::<G, V>(id, events, state.resend).map(Answer::into_wit)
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
