// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The wait for a picture's decode job, bounded by a deadline.
//!
//! Decoding runs on the image pool, whose few threads a hostile picture
//! can hold for good. A job queued behind such threads never starts, so
//! a view that waited for it would show a placeholder forever. The
//! deadline counts from the moment the job is submitted, queue time
//! included, and ends the wait with [`Decoded::Unavailable`].

use std::time::Duration;

use futures::future;
use gpui::Task;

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
    /// The pool refused the job or the deadline passed first. The bytes
    /// may decode later.
    Unavailable,
}

/// Waits for `job` until `deadline` fires. Dropping the job when the
/// deadline wins cancels it if no thread has taken it.
pub async fn within<T: Unpin + 'static>(
    job: Task<Result<T, BridgeError>>,
    deadline: Task<()>,
) -> Decoded<T> {
    match future::select(job, deadline).await {
        future::Either::Left((Ok(output), _)) => Decoded::Done(output),
        future::Either::Left((Err(BridgeError::PoolFull), _)) => Decoded::Unavailable,
        future::Either::Left((Err(failure), _)) => Decoded::Failed(failure),
        future::Either::Right(((), _job)) => Decoded::Unavailable,
    }
}
