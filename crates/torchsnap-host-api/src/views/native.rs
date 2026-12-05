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

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use torchsnap_gadget_ui::limits::TREE_NODES;
use torchsnap_gadget_ui::ui::{self, ImageRef};
use torchsnap_gadget_ui::window::{self, WindowRequest};
use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui::{
    Cmd, Effect, Event, OpenRequest, SubEntry, TaskSpec, TaskWork, View, ViewInfo,
};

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

    /// [`ErasedUi::update`] with the events of the host's own among the
    /// launcher's, in the order the lane queued them. A view that runs no
    /// tasks hears the launcher's events only.
    fn update_events(
        &self,
        session: SessionId,
        events: &[NativeEvent],
        host: &HostView,
    ) -> Result<NativeReply, String> {
        let ui: Vec<UiEvent> = events
            .iter()
            .filter_map(|event| match event {
                NativeEvent::Ui(event) => Some(event.clone()),
                NativeEvent::TaskDone(_) => None,
            })
            .collect();
        self.update(session, &ui, host)
    }

    fn close(&self, session: SessionId);

    /// Where `notify_all` queues its messages: the lane the host built for
    /// the gadget. A later lane replaces an earlier one.
    fn bind(&self, notify: Notify);

    /// Where a finished task reports to: the lane the host built for the
    /// gadget. A later lane replaces an earlier one.
    fn bind_tasks(&self, _sink: TaskSink) {}

    /// The gadget's views end: every task of every session stops at its
    /// next await.
    fn abort_tasks(&self) {}
}

/// An event of a native view's call: the launcher's, or the end of a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeEvent {
    Ui(UiEvent),
    /// The task of the session that took this id finished; its output waits
    /// in the view's host.
    TaskDone(u64),
}

/// What a native view's task tells the lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskSignal {
    /// The task under this id finished with an output.
    Done(u64),
    /// A task panicked.
    Panicked,
    /// A task of the view ended in an error the console should show.
    Warn(String),
}

/// Where a finished task reports to, with the session it belongs to.
pub type TaskSink = Arc<dyn Fn(SessionId, TaskSignal) + Send + Sync>;

/// What one call of a native view answers.
#[derive(Debug, Default)]
pub struct NativeReply {
    /// `None` when the tree equals the one the host holds.
    pub tree: Option<TreeJson>,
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
    /// The tasks of every session, which also the tasks themselves reach.
    tasks: Arc<Mutex<HashMap<SessionId, SessionTasks>>>,
    /// Where a finished task reports to.
    task_sink: Arc<Mutex<Option<TaskSink>>>,
    /// The views were stopped: a call still running, which outlasted the
    /// stop's deadline, starts tasks that are aborted at once.
    stopped: std::sync::atomic::AtomicBool,
}

/// What a session's tasks leave in the host.
#[derive(Default)]
struct SessionTasks {
    /// The task under each key, until its output is heard or it is replaced
    /// or cancelled.
    live: HashMap<String, Live>,
    /// The outputs of finished tasks, by task id, until the view hears them.
    done: HashMap<u64, Box<dyn Any + Send>>,
    next: u64,
}

struct Live {
    id: u64,
    abort: tokio::task::AbortHandle,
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
            tasks: Arc::default(),
            task_sink: Arc::default(),
            stopped: std::sync::atomic::AtomicBool::new(false),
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

    /// Take a `Cmd`'s effects into `reply` and start its tasks for
    /// `session`.
    fn absorb(&self, session: SessionId, cmd: Cmd<V::Msg>, reply: &mut NativeReply) {
        let (effects, tasks) = cmd.into_parts();
        reply.effects.extend(effects.into_iter().flatten());
        self.start_tasks(session, tasks);
    }

    fn start_tasks(&self, session: SessionId, tasks: Vec<TaskSpec<V::Msg>>) {
        for task in tasks {
            let key = task.key;
            match task.work {
                TaskWork::Message(work) => self.start_message_task(session, key, work),
                TaskWork::Run(work) => self.start_run_task(session, key, work),
                TaskWork::Cancel => forget_task(&self.tasks, session, &key),
                // A kind a later model crate adds has no meaning here.
                _ => {}
            }
        }
    }

    /// A task whose output is a message for the view's `update`. Its output
    /// waits in `done` under the task's id, and the lane queues a
    /// `TaskDone` for it among the session's events. A task that panics is
    /// reported, since tokio holds the panic only in its join handle.
    fn start_message_task(
        &self,
        session: SessionId,
        key: String,
        work: Pin<Box<dyn Future<Output = V::Msg> + Send>>,
    ) {
        let inner = torchsnap_base::runtime::spawn(work);
        let id = self.register(session, key.clone(), inner.abort_handle());
        let tasks = Arc::clone(&self.tasks);
        let sink = Arc::clone(&self.task_sink);
        torchsnap_base::runtime::spawn(async move {
            match inner.await {
                Ok(message) => {
                    let stored = lock(&tasks)
                        .get_mut(&session)
                        .filter(|tasks| tasks.live.get(&key).is_some_and(|live| live.id == id))
                        .map(|tasks| tasks.done.insert(id, Box::new(message)))
                        .is_some();
                    if stored {
                        report(&sink, session, TaskSignal::Done(id));
                    }
                }
                Err(error) if error.is_panic() => {
                    if is_live(&tasks, session, &key, id) {
                        report(&sink, session, TaskSignal::Panicked);
                    }
                }
                // Aborted: replaced, cancelled or closed.
                Err(_) => {}
            }
        });
    }

    /// A task without a message: a failure it returns is reported as a
    /// warning naming its key.
    fn start_run_task(
        &self,
        session: SessionId,
        key: String,
        work: Pin<Box<dyn Future<Output = Result<(), String>> + Send>>,
    ) {
        let inner = torchsnap_base::runtime::spawn(work);
        let id = self.register(session, key.clone(), inner.abort_handle());
        let tasks = Arc::clone(&self.tasks);
        let sink = Arc::clone(&self.task_sink);
        torchsnap_base::runtime::spawn(async move {
            let result = inner.await;
            if !is_live(&tasks, session, &key, id) {
                return;
            }
            match result {
                Ok(outcome) => {
                    forget_task_with_id(&tasks, session, &key, id);
                    if let Err(text) = outcome {
                        report(
                            &sink,
                            session,
                            TaskSignal::Warn(format!(
                                "The task `{key}` of the view {} failed: {text}",
                                V::NAME
                            )),
                        );
                    }
                }
                Err(error) if error.is_panic() => {
                    report(&sink, session, TaskSignal::Panicked);
                }
                Err(_) => {}
            }
        });
    }

    /// Records a task under `key`, replacing the one that ran under it,
    /// and returns its id.
    fn register(&self, session: SessionId, key: String, abort: tokio::task::AbortHandle) -> u64 {
        if self.stopped.load(std::sync::atomic::Ordering::SeqCst) {
            abort.abort();
            return 0;
        }
        let mut tasks = lock(&self.tasks);
        let session_tasks = tasks.entry(session).or_default();
        if let Some(old) = session_tasks.live.remove(&key) {
            old.abort.abort();
            session_tasks.done.remove(&old.id);
        }
        session_tasks.next += 1;
        let id = session_tasks.next;
        session_tasks.live.insert(key, Live { id, abort });
        id
    }

    /// The output the task `id` of `session` left, if the view may still
    /// hear it. The task is then over.
    fn take_output(&self, session: SessionId, id: u64) -> Option<V::Msg> {
        let mut tasks = lock(&self.tasks);
        let session_tasks = tasks.get_mut(&session)?;
        let output = session_tasks.done.remove(&id)?;
        session_tasks.live.retain(|_, live| live.id != id);
        output.downcast::<V::Msg>().ok().map(|message| *message)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // The maps are only held to read or change an entry, never across code
    // of a view, so a poisoned lock holds whole data.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn report(sink: &Mutex<Option<TaskSink>>, session: SessionId, signal: TaskSignal) {
    let sink = lock(sink).clone();
    if let Some(sink) = sink {
        sink(session, signal);
    }
}

fn is_live(
    tasks: &Mutex<HashMap<SessionId, SessionTasks>>,
    session: SessionId,
    key: &str,
    id: u64,
) -> bool {
    lock(tasks)
        .get(&session)
        .is_some_and(|tasks| tasks.live.get(key).is_some_and(|live| live.id == id))
}

/// Stops the task under `key` and forgets what it left.
fn forget_task(tasks: &Mutex<HashMap<SessionId, SessionTasks>>, session: SessionId, key: &str) {
    let mut tasks = lock(tasks);
    if let Some(tasks) = tasks.get_mut(&session)
        && let Some(live) = tasks.live.remove(key)
    {
        live.abort.abort();
        tasks.done.remove(&live.id);
    }
}

fn forget_task_with_id(
    tasks: &Mutex<HashMap<SessionId, SessionTasks>>,
    session: SessionId,
    key: &str,
    id: u64,
) {
    let mut tasks = lock(tasks);
    if let Some(tasks) = tasks.get_mut(&session)
        && tasks.live.get(key).is_some_and(|live| live.id == id)
    {
        tasks.live.remove(key);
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
        self.absorb(session, cmd, &mut reply);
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
        let events: Vec<NativeEvent> = events.iter().cloned().map(NativeEvent::Ui).collect();
        self.update_events(session, &events, host)
    }

    fn update_events(
        &self,
        session: SessionId,
        events: &[NativeEvent],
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
        for native_event in events {
            let event = match native_event {
                NativeEvent::Ui(ui_event) => {
                    if let UiEvent::Query(query) = ui_event {
                        open.query.clone_from(query);
                        query_changed = true;
                    }
                    event_of(&open.model, ui_event, &mut reply.warnings)
                }
                // A task's message reaches the view in the place its end
                // had among the events; one that was replaced, cancelled
                // or closed meanwhile left nothing to hear.
                NativeEvent::TaskDone(task) => self.take_output(session, *task).map(Event::Msg),
            };
            let Some(event) = event else {
                continue;
            };
            reached_view = true;
            let cmd = open.model.update(&self.context, event);
            self.absorb(session, cmd, &mut reply);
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
        // The tasks stop whether or not the view's model is still here: a
        // call that panicked took it along.
        if let Some(tasks) = lock(&self.tasks).remove(&session) {
            for live in tasks.live.values() {
                live.abort.abort();
            }
        }
        if let Some(closed) = self.sessions().remove(&session) {
            closed.model.close(&self.context);
        }
    }

    fn bind(&self, notify: Notify) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

    fn bind_tasks(&self, sink: TaskSink) {
        // A lane that binds is a gadget that starts again.
        self.stopped
            .store(false, std::sync::atomic::Ordering::SeqCst);
        *lock(&self.task_sink) = Some(sink);
    }

    fn abort_tasks(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for (_, tasks) in lock(&self.tasks).drain() {
            for live in tasks.live.values() {
                live.abort.abort();
            }
        }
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
        if node.wire_nodes() <= TREE_NODES {
            return Ok((node, tree));
        }
        let other = node.wire_nodes() - node.item_wire_nodes();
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

#[cfg(any(test, feature = "test-support"))]
#[path = "native_testing.rs"]
pub mod testing;

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
