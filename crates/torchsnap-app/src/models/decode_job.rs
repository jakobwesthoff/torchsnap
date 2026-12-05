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
//! What a missed deadline means depends on whether a thread had taken the
//! job. One that never left the queue only waited, and asking again later
//! may work. One that started and did not end hangs on its picture, and
//! asking again would hand the same picture to another thread.

use std::time::Duration;

use futures::future;
use gpui::Task;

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
    /// A thread took the job and it did not end before the deadline. The
    /// bytes hang the decoder: never submit them again.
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
        future::Either::Right(((), _task)) => {
            // Asked before the task drops: dropping it cancels the job.
            if probe.is_some_and(|probe| probe.started()) {
                Decoded::Overran
            } else {
                Decoded::Unavailable
            }
        }
    }
}
