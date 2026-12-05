// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::bridge::call::DecodeJob;
use crate::test_support::pools::PrivatePool;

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
