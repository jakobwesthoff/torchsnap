// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The executor behind `Cmd::task`: one per component instance.
//!
//! A component has one thread, no timers and no I/O of its own, so the
//! SDK needs nothing like a runtime. A task is a future that waits on
//! requests the host runs (`requests.start-*`). It is polled only inside
//! a guest call, and only when the host delivered a `completed` event for
//! something it waits on, or when it was just spawned.
//!
//! Two rules keep it sound. A future is never polled or dropped while the
//! executor is borrowed, since a poll reaches back into the executor
//! (`spawn`, `cancel_key`) and a dropped request future reaches into the
//! host (`requests.cancel`). An import is never called while the executor
//! is borrowed either, for the same reason.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use torchsnap_gadget_ui::{TaskSpec, TaskWork};

use crate::blobs::Blob;
use crate::command::{CommandError, CommandResult};
use crate::dark_mode::DarkModeError;
use crate::filesystem::{PickError, PickedFile};
use crate::http::{HttpError, HttpResponse};
use crate::images::{ImageError, TransformedImage};
use crate::imports::{
    command, dark_mode, filesystem, http, images, launchables, requests, system_actions,
    website_metadata,
};
use crate::launchables::{Launchable, LaunchablesError};
use crate::system_actions::SystemActionError;
use crate::website_metadata::{Metadata, WebsiteMetadataError};

type TaskId = u32;

/// The id the host minted for a request.
pub type RequestId = u64;

/// Who a task belongs to. A task is polled only inside a guest call made
/// for its owner, which is how the host knows whose request a `start-*`
/// import is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Owner {
    Gadget,
    /// The session of a view, by the id the host minted.
    Session(u64),
}

/// What a finished task hands back: its message for `update`, or nothing
/// (a `Cmd::run` task, whose error the SDK has already logged).
pub(crate) type TaskOutput = Option<Box<dyn Any>>;

struct Task {
    owner: Owner,
    /// A new task under the same key replaces it.
    key: String,
    /// Out of its slot while the task is polled, since a poll reaches back
    /// into the executor.
    future: Option<Pin<Box<dyn Future<Output = TaskOutput>>>>,
}

/// Reads one kind of outcome from the host.
type Taker = fn(RequestId) -> Box<dyn Any>;

/// One request a future waits on.
enum Waiting {
    Started(Taker),
    Parked(Waker, Taker),
    /// Taken from the host when its `completed` was delivered, so the
    /// outcome survives a future that is not polled in that call.
    Arrived(Box<dyn Any>),
}

#[derive(Default)]
struct Executor {
    tasks: HashMap<TaskId, Task>,
    next_task: TaskId,
    requests: HashMap<RequestId, Waiting>,
}

thread_local! {
    static EXECUTOR: RefCell<Executor> = RefCell::default();
    /// Tasks to poll, one queue per owner. Kept apart from the executor so
    /// that a waker can push while the executor is borrowed.
    static READY: RefCell<HashMap<Owner, VecDeque<TaskId>>> = RefCell::default();
}

/// A waker names its task and that task's owner. `Waker` wants
/// `Send + Sync`, which two plain values are.
struct WakeTask {
    owner: Owner,
    task: TaskId,
}

impl Wake for WakeTask {
    fn wake(self: Arc<Self>) {
        READY.with(|ready| {
            ready
                .borrow_mut()
                .entry(self.owner)
                .or_default()
                .push_back(self.task);
        });
    }
}

// =========================================================
// Tasks
// =========================================================

/// Start a task. Replaces a running task of the same owner and key.
pub(crate) fn spawn(owner: Owner, key: String, future: impl Future<Output = TaskOutput> + 'static) {
    let replaced = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let replaced = remove_key(&mut executor, owner, &key);
        let id = executor.next_task;
        executor.next_task += 1;
        executor.tasks.insert(
            id,
            Task {
                owner,
                key,
                future: Some(Box::pin(future)),
            },
        );
        READY.with(|ready| ready.borrow_mut().entry(owner).or_default().push_back(id));
        replaced
    });
    // Dropped outside the borrow: a dropped future cancels its request,
    // and that reaches into the executor.
    drop(replaced);
}

/// Stop the task of `owner` under `key`, if one runs.
pub(crate) fn cancel_key(owner: Owner, key: &str) {
    let removed = EXECUTOR.with(|executor| remove_key(&mut executor.borrow_mut(), owner, key));
    drop(removed);
}

fn remove_key(executor: &mut Executor, owner: Owner, key: &str) -> Vec<Task> {
    let ids: Vec<TaskId> = executor
        .tasks
        .iter()
        .filter(|(_, task)| task.owner == owner && task.key == key)
        .map(|(id, _)| *id)
        .collect();
    ids.iter()
        .filter_map(|id| executor.tasks.remove(id))
        .collect()
}

/// Start and cancel what a command asked for, for `owner`.
///
/// A `Cmd::task` future that finishes hands its message back boxed, and
/// the drive loop of the runtime downcasts it to the gadget's message
/// type. A `Cmd::run` future ends in a warn record when it failed.
pub(crate) fn spawn_tasks<M: 'static>(owner: Owner, tasks: Vec<TaskSpec<M>>) {
    for task in tasks {
        let key = task.key;
        match task.work {
            TaskWork::Message(work) => {
                spawn(owner, key, async move {
                    Some(Box::new(work.await) as Box<dyn Any>)
                });
            }
            TaskWork::Run(work) => {
                let task_key = key.clone();
                spawn(owner, key, async move {
                    if let Err(error) = work.await {
                        crate::warn!(
                            task = task_key.as_str();
                            "Could not finish the task `{task_key}`: {error}"
                        );
                    }
                    None
                });
            }
            TaskWork::Cancel => cancel_key(owner, &key),
        }
    }
}

/// Drop every task of `owner`, and with them what they waited on.
pub(crate) fn drop_owner(owner: Owner) {
    READY.with(|ready| ready.borrow_mut().remove(&owner));
    drop_tasks_of(owner);
    // A dropped task can wake a task it shared a future with, which may
    // be one of its own owner's.
    READY.with(|ready| ready.borrow_mut().remove(&owner));
}

fn drop_tasks_of(owner: Owner) {
    let gone: Vec<Task> = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let ids: Vec<TaskId> = executor
            .tasks
            .iter()
            .filter(|(_, task)| task.owner == owner)
            .map(|(id, _)| *id)
            .collect();
        ids.iter()
            .filter_map(|id| executor.tasks.remove(id))
            .collect()
    });
    drop(gone);
}

/// Drop the tasks of every owner: the gadget stops, or a new one starts in
/// its place.
pub(crate) fn drop_all_owners() {
    READY.with(|ready| ready.borrow_mut().clear());
    let gone: Vec<Task> = EXECUTOR.with(|executor| {
        executor
            .borrow_mut()
            .tasks
            .drain()
            .map(|(_, task)| task)
            .collect()
    });
    drop(gone);
    // What the dropped tasks woke belonged to tasks that are gone as well.
    READY.with(|ready| ready.borrow_mut().clear());
}

/// Whether tasks of `owner` are ready to be polled.
pub(crate) fn has_ready(owner: Owner) -> bool {
    READY.with(|ready| {
        ready
            .borrow()
            .get(&owner)
            .is_some_and(|queue| !queue.is_empty())
    })
}

/// Owners other than `current` whose tasks are ready: the sessions in id
/// order, for the `wake` of a result, and whether the gadget scope is among
/// them, for its `wake-gadget`. A task stays ready until its own owner's
/// call polls it, so an owner is named in every result until then.
pub(crate) fn woken(current: Owner) -> (Vec<u64>, bool) {
    READY.with(|ready| {
        let mut sessions = Vec::new();
        let mut gadget = false;
        for (owner, queue) in ready.borrow().iter() {
            if *owner == current || queue.is_empty() {
                continue;
            }
            match owner {
                Owner::Session(session) => sessions.push(*session),
                Owner::Gadget => gadget = true,
            }
        }
        sessions.sort_unstable();
        (sessions, gadget)
    })
}

/// Forget everything: tasks, parked requests and wake-ups. A test starts
/// from nothing with it.
#[cfg(feature = "testing")]
pub(crate) fn reset() {
    drop_all_owners();
    let requests = EXECUTOR.with(|executor| std::mem::take(&mut executor.borrow_mut().requests));
    drop(requests);
}

// =========================================================
// Delivery and the drive loop
// =========================================================

/// The host queued `completed(request)`. Takes the outcome at once and
/// wakes the task that waits on it.
pub(crate) fn deliver(request: RequestId) {
    let taker = EXECUTOR.with(|executor| match executor.borrow().requests.get(&request)? {
        Waiting::Started(taker) | Waiting::Parked(_, taker) => Some(*taker),
        Waiting::Arrived(_) => None,
    });
    // No entry: the future was dropped and the outcome is not wanted. The
    // host drops it when this call returns.
    let Some(taker) = taker else { return };
    // Outside the borrow: `take-*` is an import call.
    let outcome = taker(request);
    let waker = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let slot = executor.requests.get_mut(&request)?;
        match std::mem::replace(slot, Waiting::Arrived(outcome)) {
            Waiting::Parked(waker, _) => Some(waker),
            _ => None,
        }
    });
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Rounds `run` polls per guest call before it hands the rest to the next
/// call. A chain of tasks whose messages keep spawning tasks that finish
/// at once would otherwise hold the call forever.
pub(crate) const MAX_ROUNDS: u32 = 64;

/// Drive the tasks of `current`, the owner this guest call is for, and
/// hand each finished one's output to `finished`, which runs the author's
/// `update` and spawns what it returns. One round polls the tasks that
/// were ready when it began; tasks spawned or woken meanwhile wait for the
/// next round. Ends when nothing of `current` is ready, or after
/// `MAX_ROUNDS`. Returns whether tasks of `current` are still ready then,
/// so the call can ask the host for another one.
pub(crate) fn run(current: Owner, mut finished: impl FnMut(TaskOutput)) -> bool {
    for _ in 0..MAX_ROUNDS {
        let round = READY.with(|ready| ready.borrow_mut().remove(&current).unwrap_or_default());
        if round.is_empty() {
            return false;
        }
        for id in round {
            poll_task(current, id, &mut finished);
        }
    }
    READY.with(|ready| {
        ready
            .borrow()
            .get(&current)
            .is_some_and(|queue| !queue.is_empty())
    })
}

#[cfg(feature = "testing")]
thread_local! {
    static POLLING: std::cell::Cell<Option<Owner>> = const { std::cell::Cell::new(None) };
}

/// The owner whose task is being polled, which the fakes of the host's
/// `requests` import record as the owner of a start.
#[cfg(feature = "testing")]
pub(crate) fn current_owner() -> Option<Owner> {
    POLLING.with(std::cell::Cell::get)
}

#[cfg(feature = "testing")]
struct Polling(Option<Owner>);

#[cfg(feature = "testing")]
impl Polling {
    fn enter(owner: Owner) -> Self {
        Self(POLLING.with(|polling| polling.replace(Some(owner))))
    }
}

#[cfg(feature = "testing")]
impl Drop for Polling {
    fn drop(&mut self) {
        POLLING.with(|polling| polling.set(self.0));
    }
}

fn poll_task(current: Owner, id: TaskId, finished: &mut impl FnMut(TaskOutput)) {
    let taken = EXECUTOR.with(|executor| {
        let mut executor = executor.borrow_mut();
        let task = executor.tasks.get_mut(&id)?;
        task.future.take()
    });
    // Replaced or closed since it was woken.
    let Some(mut future) = taken else { return };
    let waker = Waker::from(Arc::new(WakeTask {
        owner: current,
        task: id,
    }));
    let polled = {
        #[cfg(feature = "testing")]
        let _polling = Polling::enter(current);
        future.as_mut().poll(&mut Context::from_waker(&waker))
    };
    match polled {
        Poll::Ready(output) => {
            // The task may have replaced or cancelled itself while it ran;
            // `remove` finds nothing then, and the output still counts.
            let done = EXECUTOR.with(|executor| executor.borrow_mut().tasks.remove(&id));
            drop(done);
            finished(output);
        }
        Poll::Pending => {
            let orphan = EXECUTOR.with(|executor| match executor.borrow_mut().tasks.get_mut(&id) {
                Some(task) => {
                    task.future = Some(future);
                    None
                }
                // The task cancelled itself while it ran.
                None => Some(future),
            });
            drop(orphan);
        }
    }
}

// =========================================================
// Requests
// =========================================================

/// One kind of outcome, read from the host once it has arrived.
pub(crate) trait Outcome: Sized + 'static {
    fn take(request: RequestId) -> Option<Self>;
}

fn take_boxed<T: Outcome>(request: RequestId) -> Box<dyn Any> {
    Box::new(T::take(request))
}

/// The future behind every awaited capability. It resolves to `None` only
/// when the host held no outcome by the time `completed` arrived.
pub(crate) struct Request<T> {
    id: RequestId,
    done: bool,
    output: PhantomData<fn() -> T>,
}

impl<T: Outcome> Request<T> {
    pub(crate) fn started(id: RequestId) -> Self {
        EXECUTOR.with(|executor| {
            executor
                .borrow_mut()
                .requests
                .insert(id, Waiting::Started(take_boxed::<T>));
        });
        Self {
            id,
            done: false,
            output: PhantomData,
        }
    }
}

impl<T: Outcome> Future for Request<T> {
    type Output = Option<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let id = self.id;
        let arrived = EXECUTOR.with(|executor| {
            let mut executor = executor.borrow_mut();
            match executor.requests.remove(&id) {
                Some(Waiting::Arrived(outcome)) => Some(outcome),
                Some(Waiting::Started(taker) | Waiting::Parked(_, taker)) => {
                    executor
                        .requests
                        .insert(id, Waiting::Parked(cx.waker().clone(), taker));
                    None
                }
                // Only this future removes its entry, and `started`
                // inserted one, so a missing entry means a second poll
                // after the outcome was handed over.
                None => Some(Box::new(None::<T>) as Box<dyn Any>),
            }
        });
        let Some(outcome) = arrived else {
            return Poll::Pending;
        };
        self.done = true;
        let outcome = outcome
            .downcast::<Option<T>>()
            .expect("the taker of `T` stored an `Option<T>`");
        Poll::Ready(*outcome)
    }
}

impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        if !self.done {
            let id = self.id;
            // The executor is gone when a thread ends with tasks still
            // waiting: their futures drop while its storage is destroyed,
            // and there is nothing left to forget then.
            let entry = EXECUTOR
                .try_with(|executor| executor.borrow_mut().requests.remove(&id))
                .ok();
            drop(entry);
            // Tells the host to stop the work. The host ignores an id it
            // finished or cancelled itself.
            requests::cancel(id);
        }
    }
}

impl Outcome for Result<HttpResponse, HttpError> {
    fn take(request: RequestId) -> Option<Self> {
        http::take(request).map(|outcome| outcome.map(Into::into).map_err(Into::into))
    }
}

impl Outcome for Result<Option<PickedFile>, PickError> {
    fn take(request: RequestId) -> Option<Self> {
        filesystem::take_pick_file(request).map(|outcome| {
            outcome
                .map(|picked| picked.map(Into::into))
                .map_err(Into::into)
        })
    }
}

impl Outcome for Result<CommandResult, CommandError> {
    fn take(request: RequestId) -> Option<Self> {
        command::take(request).map(|outcome| outcome.map(Into::into).map_err(Into::into))
    }
}

impl Outcome for Result<Metadata, WebsiteMetadataError> {
    fn take(request: RequestId) -> Option<Self> {
        website_metadata::take_fetch(request)
            .map(|outcome| outcome.map(Into::into).map_err(Into::into))
    }
}

impl Outcome for Result<(), SystemActionError> {
    fn take(request: RequestId) -> Option<Self> {
        system_actions::take(request).map(|outcome| outcome.map_err(Into::into))
    }
}

impl Outcome for Result<(), DarkModeError> {
    fn take(request: RequestId) -> Option<Self> {
        dark_mode::take_set(request).map(|outcome| outcome.map_err(Into::into))
    }
}

impl Outcome for Result<Vec<Launchable>, LaunchablesError> {
    fn take(request: RequestId) -> Option<Self> {
        launchables::take_list(request).map(|outcome| {
            outcome
                .map(|found| found.into_iter().map(Into::into).collect())
                .map_err(Into::into)
        })
    }
}

impl Outcome for Result<TransformedImage, ImageError> {
    fn take(request: RequestId) -> Option<Self> {
        images::take_transform(request).map(|outcome| {
            outcome
                .map(|transformed| {
                    TransformedImage::new(
                        Blob {
                            inner: transformed.content,
                        },
                        transformed.size.into(),
                    )
                })
                .map_err(Into::into)
        })
    }
}

/// A sleep has no outcome to read: its `completed` is the outcome.
pub(crate) struct Slept;

impl Outcome for Slept {
    fn take(_request: RequestId) -> Option<Self> {
        Some(Slept)
    }
}

/// Why the host did not start a request.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The manifest does not grant what the request needs: an origin off
    /// the allowed list, a command no rule accepts, an argument, a working
    /// directory, a variable or an input the rule does not allow. The text
    /// says what.
    Denied(String),
    /// The input is malformed whatever the manifest says: a URL or method
    /// that does not parse, a domain that is not a bare host.
    InvalidArgument(String),
    /// The host cannot take another request now: too many are running or
    /// waiting, the gadget is being turned off, or the view that owns the
    /// request is closed.
    Busy(String),
    /// The call that tried to start the request is not one a request may
    /// start from.
    NotInCall,
    /// Any other reason, such as a process that could not be spawned.
    Other(String),
}

impl From<crate::torchsnap::host::requests::StartError> for StartError {
    fn from(error: crate::torchsnap::host::requests::StartError) -> Self {
        use crate::torchsnap::host::requests::StartError as Wit;
        match error {
            Wit::Denied(why) => Self::Denied(why),
            Wit::InvalidArgument(why) => Self::InvalidArgument(why),
            Wit::Busy(why) => Self::Busy(why),
            Wit::NotInCall => Self::NotInCall,
            Wit::Other(why) => Self::Other(why),
        }
    }
}

impl From<StartError> for crate::torchsnap::host::requests::StartError {
    fn from(error: StartError) -> Self {
        match error {
            StartError::Denied(why) => Self::Denied(why),
            StartError::InvalidArgument(why) => Self::InvalidArgument(why),
            StartError::Busy(why) => Self::Busy(why),
            StartError::NotInCall => Self::NotInCall,
            StartError::Other(why) => Self::Other(why),
        }
    }
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied(why) => write!(f, "not permitted: {why}"),
            Self::InvalidArgument(why) => write!(f, "invalid: {why}"),
            Self::Busy(why) => write!(f, "the host is busy: {why}"),
            Self::NotInCall => {
                f.write_str("a request can only start from a call made for the gadget")
            }
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for StartError {}

/// Why an awaited request did not produce the capability's answer.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError<E> {
    /// The host did not start the request. The error says why.
    Rejected(StartError),
    /// The capability ran and answered with its own error.
    Failed(E),
    /// The request started and its completion arrived, but the host held
    /// no outcome for it.
    Lost,
}

impl<E: std::fmt::Display> std::fmt::Display for RequestError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestError::Rejected(why) => write!(f, "start the request: {why}"),
            RequestError::Failed(error) => error.fmt(f),
            RequestError::Lost => f.write_str("the host kept no outcome for this request"),
        }
    }
}

impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for RequestError<E> {}

/// A request that did not come back with an outcome of its own.
pub(crate) enum Unfinished {
    Rejected(StartError),
    Lost,
}

/// The wait on a started request, or why none started.
pub(crate) async fn awaited<T: Outcome>(
    started: Result<RequestId, crate::torchsnap::host::requests::StartError>,
) -> Result<T, Unfinished> {
    let id = started.map_err(|error| Unfinished::Rejected(error.into()))?;
    Request::<T>::started(id).await.ok_or(Unfinished::Lost)
}

/// The outcome of an awaited request as the author sees it: the
/// capability's own error, or the reason there is no outcome.
pub(crate) fn settled<T, E>(
    outcome: Result<Result<T, E>, Unfinished>,
) -> Result<T, RequestError<E>> {
    match outcome {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(RequestError::Failed(error)),
        Err(Unfinished::Rejected(why)) => Err(RequestError::Rejected(why)),
        Err(Unfinished::Lost) => Err(RequestError::Lost),
    }
}

#[cfg(test)]
#[path = "executor_tests.rs"]
mod tests;
