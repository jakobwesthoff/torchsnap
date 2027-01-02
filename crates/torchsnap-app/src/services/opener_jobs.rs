// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `OpenerJobs`: the calls of windows that hand a link or a path to the
//! platform's opener.
//!
//! The opener waits for the system to start a handler, and a panic in it
//! on GPUI's background threads or on the main thread aborts the app. The
//! calls run on a [`BlockingPool`], core's blocking pool in the app, where
//! a panic comes back as a failed task. A failure is logged here, once,
//! and also returned so a test can see it.
//!
//! Each call waits for the system at most [`OPEN_TIMEOUT`], counted from the
//! start of its job, so an open(1) that does not return holds a pool
//! thread no longer than that. Nothing cancels a call earlier.
//!
//! The struct keeps no state a view observes, so it is not an entity. A
//! caller that detaches the task lets a job that already started run to
//! its end.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use gpui::{App, Task};
use torchsnap_base::error::SharedError;
use torchsnap_gadget_services::host_api::host::OPEN_TIMEOUT;
use torchsnap_platform::{OpenLimit, Opener, PlatformResult};

use crate::bridge::call::BlockingPool;
use crate::services::app_pool::AppPool;

#[derive(Clone)]
pub struct OpenerJobs {
    opener: Arc<dyn Opener>,
    pool: BlockingPool,
}

impl OpenerJobs {
    /// Jobs on the app's pool ([`AppPool`]).
    pub fn new(opener: Arc<dyn Opener>, cx: &App) -> Self {
        Self::with_pool(opener, AppPool::of(cx))
    }

    pub fn with_pool(opener: Arc<dyn Opener>, pool: BlockingPool) -> Self {
        Self { opener, pool }
    }

    /// Jobs on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(opener: Arc<dyn Opener>) -> Self {
        Self::with_pool(opener, BlockingPool::TEST_EXECUTOR)
    }

    /// Opens `url` in the handler the system names.
    pub fn open_url(&self, url: &str, cx: &App) -> Task<Result<(), SharedError>> {
        let url = url.to_owned();
        let failure = format!(
            "Could not open {}",
            torchsnap_base::console::urls_without_secrets(&url)
        );
        self.run(cx, failure, move |opener, limit| {
            opener.open_url(&url, &limit)
        })
    }

    /// Opens the file at `path` in the application the system names.
    pub fn open_path(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("Could not open {}", path.display());
        self.run(cx, failure, move |opener, limit| {
            opener.open_path(&path, &limit)
        })
    }

    /// Shows `path` in Finder.
    pub fn reveal_path(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("Could not show {}", path.display());
        self.run(cx, failure, move |opener, limit| {
            opener.reveal_path(&path, &limit)
        })
    }

    /// Shows `path` in Finder, or the nearest folder above it that exists
    /// when `path` does not. `open -R` fails on a path that is missing, and
    /// the file of a log is created only with its first line.
    pub fn reveal_nearest(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("Could not show {}", path.display());
        // The lookup touches the disk, so it runs inside the job, and it
        // shares the job's time with the reveal.
        self.run(cx, failure, move |opener, limit| {
            let target = path
                .ancestors()
                .find(|candidate| candidate.exists())
                .unwrap_or(&path);
            opener.reveal_path(target, &limit)
        })
    }

    /// Runs `call` on the pool with the limit of its open. A failure of
    /// the call, a panic and a lost job all end in one warning that starts
    /// with `failure`.
    fn run(
        &self,
        cx: &App,
        failure: String,
        call: impl FnOnce(&dyn Opener, OpenLimit) -> PlatformResult<()> + Send + 'static,
    ) -> Task<Result<(), SharedError>> {
        let opener = self.opener.clone();
        let job = self.pool.run(cx, move || {
            // Taken when the job starts, so the time the job waited in the
            // pool's queue does not count against it.
            let limit = OpenLimit {
                deadline: Some(Instant::now() + OPEN_TIMEOUT),
                cancel: None,
            };
            call(opener.as_ref(), limit)
        });
        cx.background_executor().spawn(async move {
            let result = match job.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(SharedError::from(anyhow::Error::from(error))),
                Err(lost) => Err(SharedError::from(anyhow::Error::from(lost))),
            };
            if let Err(error) = &result {
                // The error can name the URL again.
                let reason = torchsnap_base::console::urls_without_secrets(&error.to_string());
                log::warn!(reason = reason.as_str(); "{failure}: {reason}");
            }
            result
        })
    }
}

#[cfg(test)]
#[path = "opener_jobs_tests.rs"]
mod tests;
