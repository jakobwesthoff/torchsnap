// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use tokio::sync::oneshot;

use super::*;
use crate::test_support::gate::Gate;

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
            torchsnap_core::best_effort::discard(started_tx.send(()), "the receiver may be gone");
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
        BlockingPool::Failing.run(cx, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
    });
    assert_eq!(task.await, Err(BridgeError::TaskFailed));
    assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));
}

/// The models call the check on whatever pool they decode on. On a
/// pool without image jobs it does nothing, and on the shared image
/// pool it judges no job of this test.
#[test]
fn a_check_of_a_pool_without_hung_image_jobs_does_nothing() {
    for pool in [
        BlockingPool::Core,
        BlockingPool::ImageDecode,
        BlockingPool::TestExecutor,
        BlockingPool::Failing,
        BlockingPool::Deferred,
    ] {
        pool.check_overdue();
    }
    let (private, _clock) = PrivatePool::on_manual_clock(1);
    BlockingPool::ImageDecodeOn(private).check_overdue();
    assert_eq!(private.pool().pending(), 0);
}

/// Only the image pools free places a refused picture waits for.
#[gpui::test]
async fn only_the_image_pools_tell_when_a_place_frees(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    assert!(BlockingPool::ImageDecode.places_freed().is_some());
    for pool in [
        BlockingPool::Core,
        BlockingPool::TestExecutor,
        BlockingPool::Failing,
        BlockingPool::Deferred,
    ] {
        assert!(pool.places_freed().is_none());
    }

    let private = PrivatePool::new(1);
    let mut freed = BlockingPool::ImageDecodeOn(private)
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
            torchsnap_core::runtime::IMAGE_DECODE_THREAD.to_owned()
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
            torchsnap_core::runtime::IMAGE_DECODE_THREAD.to_owned()
        ))
    );
}

#[gpui::test]
async fn a_full_image_pool_answers_pool_full_at_once(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let (hold, _arrivals) = Gate::new();
    let held: Vec<_> = (0..torchsnap_core::image_pool::MAX_PENDING)
        .map(|_| {
            let hold = hold.clone();
            private
                .pool()
                .spawn(move || hold.pass())
                .expect("the pool has room")
        })
        .collect();

    let task = cx.update(|cx| BlockingPool::ImageDecodeOn(private).run(cx, || ()));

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
        BlockingPool::ImageDecodeOn(private).run(cx, move || {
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
    let task = cx.update(|cx| BlockingPool::TestExecutor.run_port(cx, "not used", || Ok(7)));
    assert_eq!(task.await, Ok(7));
}

#[gpui::test]
async fn run_port_keeps_the_ports_own_error(cx: &mut TestAppContext) {
    let task = cx.update(|cx| {
        BlockingPool::TestExecutor.run_port(cx, "not used", || {
            Err::<(), _>(PortError::new("the disk is full"))
        })
    });
    assert_eq!(task.await, Err(PortError::new("the disk is full")));
}

#[gpui::test]
async fn run_port_words_a_lost_job_with_the_given_sentence(cx: &mut TestAppContext) {
    let task = cx.update(|cx| BlockingPool::Failing.run_port(cx, "Could not clear it", || Ok(())));
    let error = task.await.expect_err("the job was lost");
    assert_eq!(error.message, "Could not clear it");
    assert_eq!(
        error.cause.expect("the loss is the cause").to_string(),
        BridgeError::TaskFailed.to_string()
    );
}
