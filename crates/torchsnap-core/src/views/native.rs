// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Native views
//
// A native gadget runs its views in core. It holds one `ViewHost` per
// view type and returns it from `Gadget::ui`; the host gives the
// gadget a lane of its own whose target makes the calls of
// `ErasedUi`. A call runs the loop the SDK runs for a WASM view:
// `update` once per event, then `view` inside the host's window and
// `subscriptions` once, and the tree goes out only when it changed.
// The tree then takes the path a guest's tree takes, so a native view
// is held to the same rules.
// =========================================================

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use torchsnap_gadget_ui::limits::TREE_NODES;
use torchsnap_gadget_ui::ui::{self, ImageRef};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_gadget_ui::wire::WireTree;
use torchsnap_gadget_ui::{Cmd, Effect, Event, OpenRequest, SubEntry, View, ViewInfo};

use super::{HostView, Notify, OpenView, SessionId, UiEvent, ViewSubscription};

/// The calls a native gadget's lane makes into its views. They run on the
/// lane's drain, never on the main thread, so a view may block on its own
/// storage.
pub trait ErasedUi: Send + Sync {
    /// `NAME`, `PREFIX` and `RECORD_FRECENCY` of each view.
    fn describe(&self) -> Vec<ViewInfo>;

    fn open(&self, session: SessionId, request: &OpenView) -> Result<NativeReply, String>;

    /// `host` holds the window the launcher shows and whether the host
    /// refused the last tree, which then goes out again even when it did
    /// not change.
    fn update(
        &self,
        session: SessionId,
        events: &[UiEvent],
        host: &HostView,
    ) -> Result<NativeReply, String>;

    fn close(&self, session: SessionId);

    /// Where `notify_all` queues its messages: the lane the host built for
    /// the gadget. A later lane replaces an earlier one.
    fn bind(&self, notify: Notify);
}

/// What one call of a native view answers.
#[derive(Debug, Default)]
pub struct NativeReply {
    /// `None` when the tree equals the one the host holds.
    pub tree: Option<WireTree>,
    pub effects: Vec<Effect>,
    pub subscriptions: Vec<ViewSubscription>,
    /// The bytes of every `ImageRef::bytes` the view's tree names. They
    /// stay in memory, so the host takes each call's list and keeps the
    /// bytes of keys it does not hold yet.
    pub images: Vec<(String, Arc<[u8]>)>,
    /// What the call dropped, for the gadget's console.
    pub warnings: Vec<String>,
}

/// How `notify_all` addresses a view: the SDK's envelope, so one lane can
/// carry the messages of several view types.
#[derive(serde::Serialize, serde::Deserialize)]
struct Envelope {
    view: String,
    message: serde_json::Value,
}

struct Session<V> {
    model: V,
    /// The fingerprint of the tree the host holds.
    last_hash: Option<u64>,
    query: String,
    /// What the view's long matcher list found under the query.
    filter_memo: window::FilterMemo,
}

/// Core's host for the native view type `V`: the context the view shares
/// with its gadget, and the open sessions by id.
pub struct ViewHost<V: View> {
    context: Arc<V::Context>,
    sessions: Mutex<HashMap<SessionId, Session<V>>>,
    notify: Mutex<Option<Notify>>,
}

impl<V> ViewHost<V>
where
    V: View + Send,
    V::Context: Send + Sync,
    V::Msg: Send,
{
    pub fn new(context: Arc<V::Context>) -> Self {
        Self {
            context,
            sessions: Mutex::new(HashMap::new()),
            notify: Mutex::new(None),
        }
    }

    /// Send `message` to every open session of `V`, from any thread. It
    /// arrives as `Event::Msg` in each session's next call. Before the host
    /// built the gadget's lane it reaches nobody.
    pub fn notify_all(&self, message: &V::Msg) {
        let Ok(message) = serde_json::to_value(message) else {
            log::warn!("view {}: a notify message does not encode", V::NAME);
            return;
        };
        let envelope = Envelope {
            view: V::NAME.to_owned(),
            message,
        };
        let text = serde_json::to_string(&envelope).expect("a JSON value encodes");
        let notify = self
            .notify
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(notify) = notify {
            notify(None, &text);
        }
    }

    fn sessions(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Session<V>>> {
        // The map is only held to take a model out or put it back, never
        // across the view's own code, so a poisoned lock holds whole data.
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<V> ErasedUi for ViewHost<V>
where
    V: View + Send,
    V::Context: Send + Sync,
    V::Msg: Send,
{
    fn describe(&self) -> Vec<ViewInfo> {
        vec![ViewInfo::of::<V>()]
    }

    fn open(&self, session: SessionId, request: &OpenView) -> Result<NativeReply, String> {
        if request.view != V::NAME {
            return Err(format!("the gadget has no view \"{}\"", request.view));
        }
        if self.sessions().contains_key(&session) {
            return Err(format!("the session {} is open already", session.0));
        }
        let mut open = OpenRequest::new(request.query.clone());
        if let Some(argument) = &request.argument {
            open = open.with_argument(argument.clone());
        }
        let (model, cmd) = V::open(&self.context, open)?;
        let mut reply = NativeReply::default();
        absorb::<V>(cmd, &mut reply);
        let mut opened = Session {
            model,
            last_hash: None,
            query: request.query.clone(),
            filter_memo: window::FilterMemo::default(),
        };
        let window = WindowRequest {
            opening: true,
            selected: request.remembered.clone(),
            select: selected_by(&reply.effects),
            query: opened.query.clone(),
            ..WindowRequest::default()
        };
        render(
            &opened.model,
            &mut opened.last_hash,
            &mut opened.filter_memo,
            false,
            window,
            &mut reply,
        );
        self.sessions().insert(session, opened);
        Ok(reply)
    }

    fn update(
        &self,
        session: SessionId,
        events: &[UiEvent],
        host: &HostView,
    ) -> Result<NativeReply, String> {
        // The model leaves the map for the call, so a panic in the view's
        // code leaves no half-updated session behind.
        let Some(mut open) = self.sessions().remove(&session) else {
            return Err(format!("no session {} is open", session.0));
        };
        let mut reply = NativeReply::default();
        let mut query_changed = false;
        let mut reached_view = false;
        for ui_event in events {
            if let UiEvent::Query(query) = ui_event {
                open.query.clone_from(query);
                query_changed = true;
            }
            let Some(event) = event_of(&open.model, ui_event, &mut reply.warnings) else {
                continue;
            };
            reached_view = true;
            let cmd = open.model.update(&self.context, event);
            absorb::<V>(cmd, &mut reply);
        }
        open.filter_memo.set_view_unchanged(!reached_view);
        // The window the launcher shows, as the SDK builds it from the host
        // state for a WASM view.
        let defaults = WindowRequest::default();
        let shown = host.window.as_ref();
        let window = WindowRequest {
            start: shown.map_or(defaults.start, |window| window.start),
            count: shown.map_or(defaults.count, |window| window.count),
            selected: shown.and_then(|window| window.selected.clone()),
            select: selected_by(&reply.effects),
            query_changed,
            query: open.query.clone(),
            ..defaults
        };
        render(
            &open.model,
            &mut open.last_hash,
            &mut open.filter_memo,
            host.resend,
            window,
            &mut reply,
        );
        self.sessions().insert(session, open);
        Ok(reply)
    }

    fn close(&self, session: SessionId) {
        if let Some(closed) = self.sessions().remove(&session) {
            closed.model.close(&self.context);
        }
    }

    fn bind(&self, notify: Notify) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }
}

/// One event of the lane as the view's event, or `None` for one the view
/// does not take.
fn event_of<V: View>(
    model: &V,
    event: &UiEvent,
    warnings: &mut Vec<String>,
) -> Option<Event<V::Msg>> {
    Some(match event {
        UiEvent::Query(query) => Event::Query(query.clone()),
        UiEvent::Selected(stop) => Event::Selected { stop: stop.clone() },
        UiEvent::Action(command) => match serde_json::from_str(command) {
            Ok(message) => Event::Msg(message),
            Err(error) => {
                warnings.push(format!(
                    "Dropped an action of the view {}: {error}",
                    V::NAME
                ));
                return None;
            }
        },
        // The timer left the subscriptions while its tick waited.
        UiEvent::Tick(key) => Event::Msg(
            model
                .subscriptions()
                .into_entries()
                .into_iter()
                .find_map(|entry| match entry {
                    SubEntry::Every(timer) if timer.key() == key => Some(timer.message()),
                    _ => None,
                })?,
        ),
        UiEvent::Setting { key, value } => match serde_json::from_str(value) {
            Ok(value) => Event::SettingChanged {
                key: key.clone(),
                value,
            },
            Err(error) => {
                warnings.push(format!(
                    "Dropped the change of setting `{key}` for the view {}: its value is not JSON ({error})",
                    V::NAME
                ));
                return None;
            }
        },
        UiEvent::Message(text) => {
            let decoded = serde_json::from_str::<Envelope>(text).and_then(|envelope| {
                // A message for another view of the gadget passes by.
                (envelope.view == V::NAME)
                    .then(|| serde_json::from_value(envelope.message))
                    .transpose()
            });
            match decoded {
                Ok(message) => Event::Msg(message?),
                Err(error) => {
                    warnings.push(format!(
                        "Dropped a notify for the view {}: {error}",
                        V::NAME
                    ));
                    return None;
                }
            }
        }
    })
}

/// Take a `Cmd`'s effects into `reply`. A native view runs no tasks yet,
/// so they are dropped with a warning.
fn absorb<V: View>(cmd: Cmd<V::Msg>, reply: &mut NativeReply) {
    let (effects, tasks) = cmd.into_parts();
    reply.effects.extend(effects);
    if !tasks.is_empty() {
        // TODO: drive a native view's tasks on core's runtime (11.8).
        let keys: Vec<String> = tasks.into_iter().map(|task| task.key).collect();
        reply.warnings.push(format!(
            "Dropped the tasks {keys:?} of the view {}: a native view runs no tasks yet",
            V::NAME
        ));
    }
}

/// The key of the last `select` effect a call asked for.
fn selected_by(effects: &[Effect]) -> Option<String> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Select(key) => Some(key.clone()),
        _ => None,
    })
}

/// Build the tree and the subscriptions of `model` into `reply`; the tree
/// only when it differs from the one the host holds or `resend` asks.
fn render<V: View>(
    model: &V,
    last_hash: &mut Option<u64>,
    filter_memo: &mut window::FilterMemo,
    resend: bool,
    window: WindowRequest,
    reply: &mut NativeReply,
) {
    reply.subscriptions = model
        .subscriptions()
        .into_entries()
        .into_iter()
        .map(|entry| match entry {
            SubEntry::Every(timer) => ViewSubscription::Every {
                key: timer.key().to_owned(),
                milliseconds: u32::try_from(timer.interval().as_millis()).unwrap_or(u32::MAX),
            },
            SubEntry::Selection => ViewSubscription::Selection,
            SubEntry::Setting(key) => ViewSubscription::Setting(key),
            // A kind a later model crate adds: the host drops it with a
            // warning.
            _ => ViewSubscription::Extension("unknown".into()),
        })
        .collect();
    let mut build = |window: WindowRequest| {
        let node = window::scope_with_memo(window, filter_memo, || model.view());
        node.encode_with(|message| serde_json::to_string(message).map_err(|e| e.to_string()))
            .map(|tree| (node, tree))
    };
    let encoded = build(window.clone()).and_then(|(node, tree)| {
        // The window keeps its items under its own budget, but the rest of
        // the tree can take the whole past the host's cap; the view then
        // runs once more with a window that fits beside the rest.
        if tree.nodes.len() <= TREE_NODES {
            return Ok((node, tree));
        }
        let other = tree.nodes.len() - tree.item_nodes();
        let budget = TREE_NODES
            .saturating_sub(other)
            .min(window::WINDOW_NODES as usize) as u32;
        build(WindowRequest {
            node_budget: budget,
            ..window
        })
    });
    let (node, tree) = match encoded {
        Ok(built) => built,
        // A message that does not encode is a bug of the view's message
        // type; the host keeps the tree it shows.
        Err(error) => {
            reply.warnings.push(format!(
                "The tree of the view {} is not sent: {error}",
                V::NAME
            ));
            return;
        }
    };
    // The bytes live in the gadget's memory, so naming them all costs only
    // the reference counts; the host keeps the keys it does not hold yet.
    reply.images = ui::image_uses(&node)
        .into_iter()
        .filter_map(|used| match used.source {
            ImageRef::Bytes { key, bytes } => Some((key.clone(), Arc::clone(bytes))),
            _ => None,
        })
        .collect();
    let hash = tree.fingerprint();
    if resend || *last_hash != Some(hash) {
        *last_hash = Some(hash);
        reply.tree = Some(tree);
    }
}

#[cfg(test)]
#[path = "native_tests.rs"]
pub(crate) mod tests;
