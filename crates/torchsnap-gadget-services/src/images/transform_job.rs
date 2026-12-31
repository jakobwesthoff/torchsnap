// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs a gadget's transformation on an [`ImagePool`], so it shares the
//! threads of all pictures and ends when nobody waits for it any more.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use torchsnap_base::blob::{Blob, ReadBounds};
use torchsnap_gadget_ui::images::{ImageError, ImageSize, OutputFormat};

use super::image_pool::{DecodeSource, ImagePool, JobEnd, PoolJob, PoolRefused};
use super::transform::{ImageLimits, Transformed, transform};

/// How long a transformation may take, the wait for a thread included.
pub const TRANSFORM_TIMEOUT: Duration = Duration::from_secs(60);

/// How long one read of the picture may take.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// A job somebody waits for. Dropping it tells the job to end: one that no
/// thread has taken never runs, and a running one sees the flag between its
/// steps.
struct Awaited<T> {
    job: PoolJob<T>,
    abort: Arc<AtomicBool>,
}

impl<T> Drop for Awaited<T> {
    fn drop(&mut self) {
        self.abort.store(true, Ordering::Relaxed);
        self.job.cancel();
    }
}

/// `work` on a thread of `pool`, in the share of `source`. The flag it gets is
/// set once nobody waits for the result: when the future is dropped or
/// [`TRANSFORM_TIMEOUT`] has passed.
pub async fn run_on<T: Send + 'static>(
    pool: &ImagePool,
    source: DecodeSource,
    work: impl FnOnce(&Arc<AtomicBool>) -> Result<T, ImageError> + Send + 'static,
) -> Result<T, ImageError> {
    let other = |why: &str| ImageError::Other(why.to_owned());
    let abort = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&abort);
    let job = pool
        .spawn_for(source, move || work(&flag))
        .map_err(|PoolRefused| other("too many pictures wait to be decoded"))?;
    let mut awaited = Awaited { job, abort };
    match tokio::time::timeout(TRANSFORM_TIMEOUT, &mut awaited.job).await {
        Ok(Ok(result)) => result,
        Ok(Err(JobEnd::Panicked)) => Err(other("the decoder failed")),
        Ok(Err(JobEnd::Cancelled)) => Err(other("the transformation was ended")),
        Err(_elapsed) => Err(other("the picture took too long")),
    }
}

/// The picture in `blob` transformed on `pool`.
pub fn transform_on(
    pool: &'static ImagePool,
    source: DecodeSource,
    blob: Arc<dyn Blob>,
    output: OutputFormat,
    fit_within: Option<ImageSize>,
) -> impl Future<Output = Result<Transformed, ImageError>> + Send {
    run_on(pool, source, move |abort| {
        let bounds = || ReadBounds {
            deadline: Instant::now() + READ_TIMEOUT,
            abort: Some(Arc::clone(abort)),
        };
        transform(
            blob.as_ref(),
            output,
            fit_within,
            &ImageLimits::DEFAULT,
            &bounds,
            abort,
        )
    })
}

#[cfg(test)]
#[path = "transform_job_tests.rs"]
mod tests;
