// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The wait for a picture's decode job, bounded by a deadline.
//!
//! Decoding runs on the image pool, whose few threads a hostile picture
//! can hold for good. A job queued behind such threads never starts, so
//! a view that waited for it would show a placeholder forever. The
//! deadline counts from the moment the job is submitted, queue time
//! included.
//!
//! What a missed deadline means depends on how far the job had come. One
//! that never left the queue, or that a thread took only a moment before
//! the deadline, may be fine, and asking again later may work. One that
//! had been running for the pool's grace hangs on its picture, and asking
//! again would hand the same picture to another thread. One that ended as
//! the deadline fired gives its answer.

use std::time::Duration;

use futures::future;
use gpui::Task;
use torchsnap_core::runtime::JobProbe;

use crate::bridge::call::DecodeJob;
use crate::bridge::main_thread::BridgeError;

/// How long a picture may take from submission to its decoded image.
pub const DECODE_DEADLINE: Duration = Duration::from_secs(15);

/// How long a view that gave up on a picture waits before it asks again.
pub const DECODE_RETRY_AFTER: Duration = Duration::from_secs(60);

/// How a decode job ended.
pub enum Decoded<T> {
    /// The job ran and answered.
    Done(T),
    /// The job panicked or was lost. The same bytes fail again.
    Failed(BridgeError),
    /// The pool refused the job, or it waited in the queue until the
    /// deadline. The bytes may decode later.
    Unavailable,
    /// A thread had been running the job for the pool's grace and it did
    /// not end before the deadline. The bytes hang the decoder: never
    /// submit them again.
    Overran,
}

/// Waits for `job` until `deadline` fires. Dropping the job when the
/// deadline wins cancels it if no thread has taken it.
pub async fn within<T: Unpin + 'static>(job: DecodeJob<T>, deadline: Task<()>) -> Decoded<T> {
    let (task, probe) = job.into_parts();
    match future::select(task, deadline).await {
        future::Either::Left((Ok(output), _)) => Decoded::Done(output),
        future::Either::Left((Err(BridgeError::PoolFull), _)) => Decoded::Unavailable,
        future::Either::Left((Err(failure), _)) => Decoded::Failed(failure),
        future::Either::Right(((), task)) => {
            // The probe is asked before the task drops: dropping it
            // cancels the job.
            if probe.as_ref().is_some_and(JobProbe::finished) {
                // The job ended just as the deadline fired, and its answer
                // is on the way.
                return match task.await {
                    Ok(output) => Decoded::Done(output),
                    Err(BridgeError::PoolFull) => Decoded::Unavailable,
                    Err(failure) => Decoded::Failed(failure),
                };
            }
            if probe.is_some_and(|probe| probe.hung()) {
                Decoded::Overran
            } else {
                Decoded::Unavailable
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::bridge::call::{DecodeJob, PrivatePool};

    #[gpui::test]
    async fn a_job_that_ended_as_the_deadline_fired_gives_its_answer(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        // A job on the pool that has run to its end, so its probe says
        // finished.
        let private = PrivatePool::new(2);
        let ended = private.pool().spawn(|| ()).expect("the pool has room");
        let probe = ended.probe();
        for _ in 0..10_000_000 {
            if probe.finished() {
                break;
            }
            std::thread::yield_now();
        }
        assert!(probe.finished(), "the job never ended");
        // Its answer is held back until the deadline has won the race:
        // the task waits for a message the test sends afterwards.
        let (send, receive) = futures::channel::oneshot::channel::<u8>();
        let task = cx.update(|cx| {
            cx.background_executor()
                .spawn(async move { Ok(receive.await.expect("the test sends the answer")) })
        });
        let job = DecodeJob::from_parts(task, Some(probe));
        let deadline = cx.update(|cx| cx.background_executor().timer(Duration::from_secs(1)));
        cx.executor().advance_clock(Duration::from_secs(2));

        let (outcome, ()) = futures::join!(within(job, deadline), async {
            // Polled after `within` saw the deadline and the finished job.
            torchsnap_core::best_effort::discard(send.send(5), "the waiter is still there");
        });

        assert!(
            matches!(outcome, Decoded::Done(5)),
            "a job that ended is not an overrun"
        );
    }
}
