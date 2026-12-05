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

use crate::command::{CommandError, CommandResult};
use crate::http::{HttpError, HttpResponse};
use crate::imports::{command, http, requests, website_metadata};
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
                            "The task `{task_key}` failed: {error}"
                        );
                    }
                    None
                });
            }
            TaskWork::Cancel => cancel_key(owner, &key),
            // A case the model crate adds later has no meaning here.
            _ => {}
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
    PermissionDenied(String),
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
            Wit::PermissionDenied(why) => Self::PermissionDenied(why),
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
            StartError::PermissionDenied(why) => Self::PermissionDenied(why),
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
            Self::PermissionDenied(why) => write!(f, "not permitted: {why}"),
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
            RequestError::Rejected(why) => write!(f, "request not started: {why}"),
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
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use crate::testing::{self, Fakes};
    use crate::torchsnap::host::http::{HttpMethod, HttpRequest};

    use super::*;

    fn get() -> HttpRequest {
        HttpRequest {
            url: "https://a.test/".to_owned(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: None,
            timeout_ms: None,
            max_body_bytes: None,
            insecure_tls: false,
            props: Vec::new(),
        }
    }

    fn start() -> RequestId {
        http::start(&get()).expect("the fake starts it")
    }

    #[test]
    fn dropping_a_request_future_that_waits_cancels_the_request_once() {
        testing::fakes();
        let id = start();
        let future = Request::<Result<HttpResponse, HttpError>>::started(id);

        drop(future);

        assert_eq!(Fakes::current().cancelled_requests(), [id]);
    }

    #[test]
    fn a_request_future_that_delivered_its_outcome_cancels_nothing() {
        testing::fakes();
        let id = start();
        let mut future = Box::pin(Request::<Result<HttpResponse, HttpError>>::started(id));
        Fakes::current().finish_http(id, Err(HttpError::Timeout));
        deliver(id);
        let mut cx = Context::from_waker(Waker::noop());

        let polled = future.as_mut().poll(&mut cx);

        assert!(matches!(polled, Poll::Ready(Some(Err(HttpError::Timeout)))));
        drop(future);
        assert!(Fakes::current().cancelled_requests().is_empty());
    }

    #[test]
    fn a_completion_nobody_waits_for_is_ignored() {
        testing::fakes();

        deliver(4711);

        assert!(Fakes::current().cancelled_requests().is_empty());
    }

    #[test]
    fn a_completion_the_host_holds_no_outcome_for_resolves_to_none() {
        testing::fakes();
        let id = start();
        let mut future = Box::pin(Request::<Result<HttpResponse, HttpError>>::started(id));

        deliver(id);

        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(future.as_mut().poll(&mut cx), Poll::Ready(None)));
    }

    #[test]
    fn a_task_waits_until_its_completion_is_delivered() {
        testing::fakes();
        let id = start();
        let seen = Rc::new(Cell::new(false));
        let flag = Rc::clone(&seen);
        spawn(Owner::Gadget, "wait".to_owned(), async move {
            let outcome = Request::<Result<HttpResponse, HttpError>>::started(id).await;
            flag.set(outcome.is_some());
            None
        });

        assert!(
            !run(Owner::Gadget, |_| {}),
            "nothing is ready after the wait began"
        );
        assert!(!seen.get());
        Fakes::current().finish_http(id, Err(HttpError::Timeout));
        deliver(id);
        run(Owner::Gadget, |_| {});

        assert!(seen.get());
    }

    #[test]
    fn dropping_an_owner_cancels_what_its_tasks_wait_on() {
        testing::fakes();
        let id = start();
        spawn(Owner::Gadget, "wait".to_owned(), async move {
            let _ = Request::<Result<HttpResponse, HttpError>>::started(id).await;
            None
        });
        run(Owner::Gadget, |_| {});

        drop_owner(Owner::Gadget);

        assert_eq!(Fakes::current().cancelled_requests(), [id]);
    }

    #[test]
    fn the_round_bound_leaves_ready_tasks_and_says_so() {
        testing::fakes();
        // A task that wakes itself every poll stays ready for ever.
        spawn(Owner::Gadget, "spin".to_owned(), async {
            std::future::poll_fn(|cx| {
                cx.waker().wake_by_ref();
                Poll::<()>::Pending
            })
            .await;
            None
        });

        let more = run(Owner::Gadget, |_| {});

        assert!(more);
        drop_owner(Owner::Gadget);
        assert!(!run(Owner::Gadget, |_| {}));
    }

    fn waiting_task(owner: Owner, key: &str, id: RequestId) {
        spawn(owner, key.to_owned(), async move {
            let _ = Request::<Result<HttpResponse, HttpError>>::started(id).await;
            None
        });
    }

    #[test]
    fn woken_names_the_other_owners_with_ready_tasks_and_never_the_current_one() {
        testing::fakes();
        waiting_task(Owner::Session(2), "a", start());
        waiting_task(Owner::Session(1), "b", start());
        waiting_task(Owner::Gadget, "c", start());

        assert_eq!(woken(Owner::Session(3)), (vec![1, 2], true));
        assert_eq!(woken(Owner::Gadget), (vec![1, 2], false));
        assert_eq!(woken(Owner::Session(1)), (vec![2], true));

        run(Owner::Session(1), |_| {});
        assert_eq!(
            woken(Owner::Gadget),
            (vec![2], false),
            "its queue is empty now"
        );
        drop_all_owners();
    }

    #[test]
    fn a_task_is_ready_while_its_queue_holds_it_and_not_after_the_owner_ran() {
        testing::fakes();
        waiting_task(Owner::Session(1), "a", start());
        assert!(has_ready(Owner::Session(1)));
        assert!(!has_ready(Owner::Session(2)));
        assert!(!has_ready(Owner::Gadget));

        run(Owner::Session(1), |_| {});

        assert!(!has_ready(Owner::Session(1)));
        drop_all_owners();
    }

    #[test]
    fn the_same_key_in_two_sessions_is_two_tasks() {
        testing::fakes();
        let (first, second) = (start(), start());
        waiting_task(Owner::Session(1), "fetch", first);
        waiting_task(Owner::Session(2), "fetch", second);
        run(Owner::Session(1), |_| {});
        run(Owner::Session(2), |_| {});

        let third = start();
        waiting_task(Owner::Session(1), "fetch", third);

        assert_eq!(
            Fakes::current().cancelled_requests(),
            [first],
            "a replace in session 1 cancels only session 1's request"
        );
        drop_all_owners();
    }

    #[test]
    fn dropping_a_session_cancels_only_its_requests() {
        testing::fakes();
        let (mine, theirs, gadgets) = (start(), start(), start());
        waiting_task(Owner::Session(1), "a", mine);
        waiting_task(Owner::Session(2), "a", theirs);
        waiting_task(Owner::Gadget, "a", gadgets);
        for owner in [Owner::Session(1), Owner::Session(2), Owner::Gadget] {
            run(owner, |_| {});
        }

        drop_owner(Owner::Session(1));

        assert_eq!(Fakes::current().cancelled_requests(), [mine]);
        drop_all_owners();
    }

    #[test]
    fn dropping_every_owner_cancels_what_all_of_them_wait_on() {
        testing::fakes();
        let (a, b, c) = (start(), start(), start());
        waiting_task(Owner::Session(1), "a", a);
        waiting_task(Owner::Session(2), "a", b);
        waiting_task(Owner::Gadget, "a", c);
        for owner in [Owner::Session(1), Owner::Session(2), Owner::Gadget] {
            run(owner, |_| {});
        }

        drop_all_owners();

        let mut cancelled = Fakes::current().cancelled_requests();
        cancelled.sort_unstable();
        assert_eq!(cancelled, [a, b, c]);
        assert!(!has_ready(Owner::Gadget) && !has_ready(Owner::Session(1)));
    }

    #[test]
    fn a_task_woken_from_another_owner_waits_for_its_own_call() {
        testing::fakes();
        let ran = Rc::new(Cell::new(false));
        let gate = Rc::new(Cell::new(None::<Waker>));
        let (flag, parked) = (Rc::clone(&ran), Rc::clone(&gate));
        spawn(Owner::Session(1), "waits".to_owned(), async move {
            std::future::poll_fn(|cx| {
                if flag.get() {
                    return Poll::Ready(());
                }
                parked.set(Some(cx.waker().clone()));
                Poll::Pending
            })
            .await;
            None
        });
        run(Owner::Session(1), |_| {});
        let waker = gate.take().expect("the task parked its waker");
        ran.set(true);

        // A task of the gadget scope wakes it.
        spawn(Owner::Gadget, "wakes".to_owned(), async move {
            waker.wake();
            None
        });
        run(Owner::Gadget, |_| {});

        assert_eq!(woken(Owner::Gadget), (vec![1], false));
        let mut finished = 0;
        run(Owner::Session(1), |_| finished += 1);
        assert_eq!(finished, 1, "it ran in a call for its own owner");
        drop_all_owners();
    }

    #[test]
    fn current_owner_is_the_owner_whose_tasks_run_and_none_outside() {
        testing::fakes();
        let seen = Rc::new(Cell::new(None));
        let sink = Rc::clone(&seen);
        spawn(Owner::Session(5), "look".to_owned(), async move {
            sink.set(Some(current_owner()));
            None
        });
        assert_eq!(current_owner(), None);

        run(Owner::Session(5), |_| {});

        assert_eq!(seen.take(), Some(Some(Owner::Session(5))));
        assert_eq!(current_owner(), None);
    }

    #[test]
    fn a_rejected_start_keeps_the_error_the_host_gave() {
        let cases = [
            (
                StartError::PermissionDenied("no grant".to_owned()),
                "request not started: not permitted: no grant",
            ),
            (
                StartError::InvalidArgument("bad url".to_owned()),
                "request not started: invalid: bad url",
            ),
            (
                StartError::Busy("too many".to_owned()),
                "request not started: the host is busy: too many",
            ),
            (
                StartError::NotInCall,
                "request not started: a request can only start from a call made for the gadget",
            ),
            (
                StartError::Other("spawn failed".to_owned()),
                "request not started: spawn failed",
            ),
        ];
        for (error, text) in cases {
            let settled: Result<u8, RequestError<String>> =
                settled(Err(Unfinished::Rejected(error.clone())));

            assert_eq!(settled, Err(RequestError::Rejected(error)));
            assert_eq!(settled.expect_err("rejected").to_string(), text);
        }
    }

    #[test]
    fn an_outcome_the_host_kept_none_of_is_lost() {
        let lost: Result<u8, RequestError<String>> = settled(Err(Unfinished::Lost));

        assert_eq!(lost, Err(RequestError::Lost));
        assert_eq!(
            lost.expect_err("lost").to_string(),
            "the host kept no outcome for this request"
        );
    }

    #[test]
    fn a_started_request_the_host_holds_no_outcome_for_is_lost() {
        testing::fakes();
        let id = start();
        let mut future = Box::pin(awaited::<Result<HttpResponse, HttpError>>(Ok(id)));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(
            future.as_mut().poll(&mut cx).is_pending(),
            "waits for the host"
        );
        deliver(id);

        let polled = future.as_mut().poll(&mut cx);

        assert!(
            matches!(polled, Poll::Ready(Err(Unfinished::Lost))),
            "the completion arrived and the host held nothing"
        );
    }

    #[test]
    fn a_wire_start_error_becomes_the_sdk_error_of_the_same_case() {
        use crate::torchsnap::host::requests::StartError as Wit;
        assert_eq!(
            StartError::from(Wit::PermissionDenied("a".into())),
            StartError::PermissionDenied("a".into())
        );
        assert_eq!(
            StartError::from(Wit::InvalidArgument("b".into())),
            StartError::InvalidArgument("b".into())
        );
        assert_eq!(
            StartError::from(Wit::Busy("c".into())),
            StartError::Busy("c".into())
        );
        assert_eq!(StartError::from(Wit::NotInCall), StartError::NotInCall);
        assert_eq!(
            StartError::from(Wit::Other("d".into())),
            StartError::Other("d".into())
        );
    }

    #[test]
    fn a_capability_error_stays_the_capability_error() {
        let failed: Result<u8, RequestError<String>> = settled(Ok(Err("boom".to_owned())));

        assert_eq!(failed, Err(RequestError::Failed("boom".to_owned())));
        assert_eq!(failed.expect_err("failed").to_string(), "boom");
    }

    #[test]
    fn a_refused_start_never_reaches_the_executor() {
        testing::fakes();
        let mut future = Box::pin(async {
            awaited::<Slept>(Err(crate::torchsnap::host::requests::StartError::Busy(
                "too many".to_owned(),
            )))
            .await
            .map(|_| ())
        });
        let mut cx = Context::from_waker(Waker::noop());

        let polled = future.as_mut().poll(&mut cx);

        assert!(matches!(
            polled,
            Poll::Ready(Err(Unfinished::Rejected(StartError::Busy(ref why)))) if why == "too many"
        ));
    }
}
