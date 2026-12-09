// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use gpui::TestAppContext;
use tokio::sync::oneshot;

use super::*;
use crate::test_support::gate::Gate;
use crate::test_support::pools::PrivatePool;

#[gpui::test]
async fn call_returns_the_futures_output(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let task = cx.update(|cx| call(cx, async { 6 * 7 }));
    assert_eq!(task.await, Ok(42));
}

#[gpui::test]
async fn call_blocking_returns_the_closures_output(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let task = cx.update(|cx| call_blocking(cx, || "done"));
    assert_eq!(task.await, Ok("done"));
}

#[gpui::test]
async fn dropping_the_task_aborts_the_core_future(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (started_tx, started) = oneshot::channel::<()>();
    let (guard, dropped) = oneshot::channel::<()>();
    let task = cx.update(|cx| {
        call(cx, async move {
            // Held until the future is dropped; never sent.
            let _guard = guard;
            torchsnap_base::best_effort::discard(started_tx.send(()), "the receiver may be gone");
            std::future::pending::<()>().await;
        })
    });
    started.await.expect("the future started");
    drop(task);
    assert!(dropped.await.is_err(), "the future was dropped");
}

#[gpui::test]
async fn the_failing_pool_loses_the_job_without_running_it(cx: &mut TestAppContext) {
    let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    let task = cx.update(|cx| {
        BlockingPool::FAILING.run(cx, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
    });
    assert_eq!(task.await, Err(BridgeError::TaskFailed));
    assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
}

// ---- a runner that starts jobs as tasks of its own ------------

/// A runner whose job is a task of its own, which starts when the test
/// releases it, so the test decides whether the job started before the
/// call's task was dropped.
#[derive(Debug)]
struct Held {
    release: std::sync::Mutex<Option<futures::channel::oneshot::Receiver<()>>>,
}

impl JobRunner for Held {
    fn dispatch(&self, cx: &App, job: Box<dyn FnOnce() + Send>) -> Dispatch {
        let release = self
            .release
            .lock()
            .expect("no panic holds the lock")
            .take()
            .expect("one job per runner");
        Dispatch::Task(cx.background_executor().spawn(async move {
            torchsnap_base::best_effort::discard(
                release.await,
                "a dropped release lets the job go as well",
            );
            job();
        }))
    }
}

/// The pool of a [`Held`] runner and the sender that releases its job.
fn held() -> (BlockingPool, futures::channel::oneshot::Sender<()>) {
    let (sender, receiver) = futures::channel::oneshot::channel();
    let runner: &'static Held = Box::leak(Box::new(Held {
        release: std::sync::Mutex::new(Some(receiver)),
    }));
    (BlockingPool::Runner(runner), sender)
}

#[gpui::test]
async fn a_job_a_runner_started_answers_with_its_result(cx: &mut TestAppContext) {
    let (pool, release) = held();
    let task = cx.update(|cx| pool.run(cx, || 7));
    release.send(()).expect("the job waits for the release");
    assert_eq!(task.await, Ok(7));
}

#[gpui::test]
fn dropping_the_task_of_a_runner_job_that_did_not_start_never_runs_it(cx: &mut TestAppContext) {
    let (pool, release) = held();
    let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    let task = cx.update(|cx| {
        pool.run(cx, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
    });
    drop(task);
    // GPUI cancels a dropped task when the executor next runs, which also
    // drops the runner's task held inside it.
    cx.run_until_parked();
    // The job is gone with its task, so nobody receives the release.
    torchsnap_base::best_effort::discard(release.send(()), "the cancelled job no longer waits");
    cx.run_until_parked();
    assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
}

/// The shared pool is the one that tells a waiter whether its job started:
/// a decode on it has a probe, a job on any other pool has none.
#[gpui::test]
async fn a_decode_on_the_shared_image_pool_is_tracked(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let job = cx.update(|cx| {
        BlockingPool::ImageDecode.run_decode(cx, DecodeSource::Gadget(gid("pins")), || 5)
    });
    assert!(job.probe().is_some(), "the shared pool tracks its jobs");
    assert_eq!(job.into_task().await, Ok(5));

    let untracked = cx.update(|cx| {
        BlockingPool::TEST_EXECUTOR.run_decode(cx, DecodeSource::Gadget(gid("pins")), || 5)
    });
    assert!(untracked.probe().is_none());
}

/// The models call the check on whatever pool they decode on. On a
/// pool without image jobs it does nothing, and on the shared image
/// pool it judges no job of this test.
#[test]
fn a_check_of_a_pool_without_hung_image_jobs_does_nothing() {
    for pool in [
        BlockingPool::Core,
        BlockingPool::ImageDecode,
        BlockingPool::TEST_EXECUTOR,
        BlockingPool::FAILING,
        BlockingPool::DEFERRED,
    ] {
        pool.check_overdue();
    }
    let (private, _clock) = PrivatePool::on_manual_clock(1);
    private.blocking().check_overdue();
    assert_eq!(private.pool().pending(), 0);
}

/// Only the image pools free places a refused picture waits for.
#[gpui::test]
async fn only_the_image_pools_tell_when_a_place_frees(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    assert!(BlockingPool::ImageDecode.places_freed().is_some());
    for pool in [
        BlockingPool::Core,
        BlockingPool::TEST_EXECUTOR,
        BlockingPool::FAILING,
        BlockingPool::DEFERRED,
    ] {
        assert!(pool.places_freed().is_none());
    }

    let private = PrivatePool::new(1);
    let mut freed = private
        .blocking()
        .places_freed()
        .expect("a private image pool tells");
    freed.borrow_and_update();
    let job = private.pool().spawn(|| ()).expect("the pool has room");
    job.await.expect("the job ends");
    assert!(freed.has_changed().expect("the pool lives"));
}

#[gpui::test]
async fn a_panicking_job_is_a_failed_task(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let task = cx.update(|cx| call_blocking(cx, || -> u8 { panic!("the job fails") }));
    assert_eq!(task.await, Err(BridgeError::TaskFailed));
}

#[gpui::test]
async fn call_image_decode_runs_on_the_image_pool(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let task = cx.update(|cx| {
        call_image_decode(cx, ImagePool::shared(), None, || {
            std::thread::current().name().map(str::to_owned)
        })
        .into_task()
    });
    assert_eq!(
        task.await,
        Ok(Some(
            torchsnap_base::runtime::IMAGE_DECODE_THREAD.to_owned()
        ))
    );
}

#[gpui::test]
async fn the_image_decode_pool_runs_a_plain_job_on_the_image_pool(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let task = cx.update(|cx| {
        BlockingPool::ImageDecode.run(cx, || std::thread::current().name().map(str::to_owned))
    });
    assert_eq!(
        task.await,
        Ok(Some(
            torchsnap_base::runtime::IMAGE_DECODE_THREAD.to_owned()
        ))
    );
}

#[gpui::test]
async fn a_full_image_pool_answers_pool_full_at_once(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let (hold, _arrivals) = Gate::new();
    let held: Vec<_> = (0..torchsnap_gadget_services::images::image_pool::MAX_PENDING)
        .map(|_| {
            let hold = hold.clone();
            private
                .pool()
                .spawn(move || hold.pass())
                .expect("the pool has room")
        })
        .collect();

    let task = cx.update(|cx| private.blocking().run(cx, || ()));

    let answer = task.await;
    hold.open();
    for job in held {
        job.await.expect("the held job ends");
    }
    assert_eq!(answer, Err(BridgeError::PoolFull));
}

#[gpui::test]
async fn dropping_the_task_of_a_queued_image_decode_never_runs_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let (hold, arrivals) = Gate::new();
    let held: Vec<_> = (0..2)
        .map(|_| {
            let hold = hold.clone();
            private
                .pool()
                .spawn(move || hold.pass())
                .expect("the pool has room")
        })
        .collect();
    arrivals.wait(2);
    let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran.clone();
    let queued = cx.update(|cx| {
        private.blocking().run(cx, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
    });

    drop(queued);
    // A dropped GPUI task releases its future when the executor next
    // runs, and that is what aborts the pool job.
    cx.run_until_parked();
    hold.open();
    for job in held {
        job.await.expect("the held job ends");
    }
    // No job is left in the pool: a queued one that was not cancelled has run.
    private.wait_idle();

    assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
}

#[gpui::test]
async fn run_port_hands_on_the_ports_answer(cx: &mut TestAppContext) {
    let task = cx.update(|cx| BlockingPool::TEST_EXECUTOR.run_port(cx, "not used", || Ok(7)));
    assert_eq!(task.await, Ok(7));
}

#[gpui::test]
async fn run_port_keeps_the_ports_own_error(cx: &mut TestAppContext) {
    let task = cx.update(|cx| {
        BlockingPool::TEST_EXECUTOR.run_port(cx, "not used", || {
            Err::<(), _>(PortError::new("the disk is full"))
        })
    });
    assert_eq!(task.await, Err(PortError::new("the disk is full")));
}

#[gpui::test]
async fn run_port_words_a_lost_job_with_the_given_sentence(cx: &mut TestAppContext) {
    let task = cx.update(|cx| BlockingPool::FAILING.run_port(cx, "Could not clear it", || Ok(())));
    let error = task.await.expect_err("the job was lost");
    assert_eq!(error.message, "Could not clear it");
    assert_eq!(
        error.cause.expect("the loss is the cause").to_string(),
        BridgeError::TaskFailed.to_string()
    );
}

/// The decodes of one source share a number of waiting places, and another
/// source has places of its own.
#[gpui::test]
async fn decodes_of_one_source_share_their_waiting_places(cx: &mut TestAppContext) {
    use torchsnap_gadget_services::images::image_pool::MAX_WAITING_PER_SOURCE;
    cx.executor().allow_parking();
    let private = PrivatePool::new(1);
    let (gate, arrivals) = Gate::new();
    let held = private
        .pool()
        .spawn({
            let gate = gate.clone();
            move || gate.pass()
        })
        .expect("the pool has room");
    arrivals.wait(1);
    let pool = private.blocking();
    let gadget = |name: &str| DecodeSource::Gadget(gid(name));

    let waiting: Vec<_> = (0..MAX_WAITING_PER_SOURCE)
        .map(|_| cx.update(|cx| pool.run_decode(cx, gadget("a"), || ())))
        .collect();
    let refused = cx.update(|cx| pool.run_decode(cx, gadget("a"), || ()));
    let other = cx.update(|cx| pool.run_decode(cx, gadget("b"), || ()));

    assert_eq!(refused.into_task().await, Err(BridgeError::PoolFull));
    gate.open();
    held.await.expect("the held job ends");
    for job in waiting {
        assert_eq!(job.into_task().await, Ok(()));
    }
    assert_eq!(other.into_task().await, Ok(()));
    private.wait_idle();
}
