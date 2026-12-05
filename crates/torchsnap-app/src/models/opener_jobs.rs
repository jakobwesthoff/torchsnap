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
//! The struct keeps no state a view observes, so it is not an entity. A
//! caller that detaches the task lets a job that already started run to
//! its end.

use std::path::Path;
use std::sync::Arc;

use gpui::{App, Task};
use torchsnap_core::error::SharedError;
use torchsnap_platform::{OpenLimit, Opener, PlatformResult};

use crate::bridge::call::BlockingPool;
use crate::models::login_item::PoolOverride;

#[derive(Clone)]
pub struct OpenerJobs {
    opener: Arc<dyn Opener>,
    pool: BlockingPool,
}

impl OpenerJobs {
    /// Jobs on core's pool, or on the pool a [`PoolOverride`] names for
    /// window tests that have no core runtime.
    pub fn new(opener: Arc<dyn Opener>, cx: &App) -> Self {
        let pool = cx
            .try_global::<PoolOverride>()
            .map_or(BlockingPool::Core, |over| over.0);
        Self::with_pool(opener, pool)
    }

    pub fn with_pool(opener: Arc<dyn Opener>, pool: BlockingPool) -> Self {
        Self { opener, pool }
    }

    /// Jobs on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    pub fn on_test_executor(opener: Arc<dyn Opener>) -> Self {
        Self::with_pool(opener, BlockingPool::TestExecutor)
    }

    /// Opens `url` in the handler the system names.
    pub fn open_url(&self, url: &str, cx: &App) -> Task<Result<(), SharedError>> {
        let url = url.to_owned();
        let failure = format!("cannot open {url}");
        self.run(cx, failure, move |opener| {
            opener.open_url(&url, &OpenLimit::none())
        })
    }

    /// Opens the file at `path` in the application the system names.
    pub fn open_path(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("cannot open {}", path.display());
        self.run(cx, failure, move |opener| {
            opener.open_path(&path, &OpenLimit::none())
        })
    }

    /// Shows `path` in Finder.
    pub fn reveal_path(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("cannot show {}", path.display());
        self.run(cx, failure, move |opener| {
            opener.reveal_path(&path, &OpenLimit::none())
        })
    }

    /// Shows `path` in Finder, or the nearest folder above it that exists
    /// when `path` does not. `open -R` fails on a path that is missing, and
    /// the file of a log is created only with its first line.
    pub fn reveal_nearest(&self, path: &Path, cx: &App) -> Task<Result<(), SharedError>> {
        let path = path.to_owned();
        let failure = format!("cannot show {}", path.display());
        // The lookup touches the disk, so it runs inside the job.
        self.run(cx, failure, move |opener| {
            let target = path
                .ancestors()
                .find(|candidate| candidate.exists())
                .unwrap_or(&path);
            opener.reveal_path(target, &OpenLimit::none())
        })
    }

    /// Runs `call` on the pool. A failure of the call, a panic and a lost
    /// job all end in one warning that starts with `failure`.
    fn run(
        &self,
        cx: &App,
        failure: String,
        call: impl FnOnce(&dyn Opener) -> PlatformResult<()> + Send + 'static,
    ) -> Task<Result<(), SharedError>> {
        let opener = self.opener.clone();
        let job = self.pool.run(cx, move || call(opener.as_ref()));
        cx.background_executor().spawn(async move {
            let result = match job.await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(SharedError::from(anyhow::Error::from(error))),
                Err(lost) => Err(SharedError::from(anyhow::Error::from(lost))),
            };
            if let Err(error) = &result {
                log::warn!("{failure}: {error}");
            }
            result
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use futures::StreamExt as _;
    use gpui::TestAppContext;
    use torchsnap_platform::PlatformError;
    use torchsnap_platform::fake::Fake;

    use super::*;
    use crate::test_support::probe_opener::ProbeOpener;

    fn on_test_executor(fake: &Fake) -> OpenerJobs {
        OpenerJobs::with_pool(fake.platform().opener, BlockingPool::TestExecutor)
    }

    #[gpui::test]
    async fn the_link_reaches_the_opener(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let jobs = on_test_executor(&fake);

        let outcome = cx
            .update(|cx| jobs.open_url("https://torchsnap.app/docs", cx))
            .await;

        assert_eq!(outcome, Ok(()));
        assert_eq!(
            fake.calls(),
            ["Opener::open_url https://torchsnap.app/docs"]
        );
    }

    #[gpui::test]
    async fn the_file_reaches_the_opener_to_open(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let jobs = on_test_executor(&fake);

        let outcome = cx
            .update(|cx| jobs.open_path(Path::new("/tmp/notices.txt"), cx))
            .await;

        assert_eq!(outcome, Ok(()));
        assert_eq!(fake.calls(), ["Opener::open_path /tmp/notices.txt"]);
    }

    #[gpui::test]
    async fn the_file_reaches_the_opener_to_reveal(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let jobs = on_test_executor(&fake);

        let outcome = cx
            .update(|cx| jobs.reveal_path(Path::new("/tmp/settings.json"), cx))
            .await;

        assert_eq!(outcome, Ok(()));
        assert_eq!(fake.calls(), ["Opener::reveal_path /tmp/settings.json"]);
    }

    #[gpui::test]
    async fn the_nearest_reveal_shows_the_file_when_it_exists(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("torchsnap.log");
        std::fs::write(&file, "x").expect("a file");
        let fake = Fake::new();
        let jobs = on_test_executor(&fake);

        let outcome = cx.update(|cx| jobs.reveal_nearest(&file, cx)).await;

        assert_eq!(outcome, Ok(()));
        assert_eq!(
            fake.calls(),
            [format!("Opener::reveal_path {}", file.display())]
        );
    }

    #[gpui::test]
    async fn the_nearest_reveal_shows_the_nearest_folder_that_exists(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let folder = dir.path().join("Logs");
        std::fs::create_dir(&folder).expect("a folder");
        let fake = Fake::new();
        let jobs = on_test_executor(&fake);

        let outcome = cx
            .update(|cx| jobs.reveal_nearest(&folder.join("Torchsnap/torchsnap.log"), cx))
            .await;

        assert_eq!(outcome, Ok(()));
        assert_eq!(
            fake.calls(),
            [format!("Opener::reveal_path {}", folder.display())]
        );
    }

    #[gpui::test]
    async fn a_refusing_opener_answers_with_its_error_and_logs_it(cx: &mut TestAppContext) {
        let fake = Fake::new();
        fake.fail("Opener::open_url");
        let jobs = on_test_executor(&fake);

        let mut task = None;
        let records = crate::test_support::log_capture::logged_during(|| {
            task = Some(cx.update(|cx| jobs.open_url("https://torchsnap.app/", cx)));
            cx.run_until_parked();
        });
        let outcome = task.expect("the call started").await;

        let error = outcome.expect_err("the opener refuses");
        assert!(
            error.downcast_ref::<PlatformError>().is_some(),
            "the platform's error is the cause: {error}"
        );
        assert!(records.iter().any(|record| {
            record.level == log::Level::Warn
                && record
                    .message
                    .starts_with("cannot open https://torchsnap.app/: ")
        }));
    }

    #[gpui::test]
    async fn a_lost_job_never_calls_the_opener_and_is_logged(cx: &mut TestAppContext) {
        let fake = Fake::new();
        let jobs = OpenerJobs::with_pool(fake.platform().opener, BlockingPool::Failing);

        let mut task = None;
        let records = crate::test_support::log_capture::logged_during(|| {
            task = Some(cx.update(|cx| jobs.reveal_path(Path::new("/tmp/a"), cx)));
            cx.run_until_parked();
        });
        let outcome = task.expect("the call started").await;

        let error = outcome.expect_err("the job was lost");
        assert_eq!(error.to_string(), "a background task failed");
        assert!(fake.calls().is_empty());
        assert!(
            records
                .iter()
                .any(|record| { record.message == "cannot show /tmp/a: a background task failed" })
        );
    }

    #[gpui::test]
    async fn the_call_runs_on_a_pool_thread(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (probe, mut seen) = ProbeOpener::new(false);
        let jobs = OpenerJobs::with_pool(probe, BlockingPool::Core);

        let outcome = cx
            .update(|cx| jobs.open_url("https://torchsnap.app/", cx))
            .await;

        assert_eq!(outcome, Ok(()));
        let thread = seen.next().await.expect("the opener ran");
        assert_ne!(thread, std::thread::current().id());
    }

    #[gpui::test]
    async fn a_panicking_opener_is_a_failed_task_and_not_an_abort(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (probe, _seen) = ProbeOpener::new(true);
        let jobs = OpenerJobs::with_pool(probe, BlockingPool::Core);

        let outcome = cx
            .update(|cx| jobs.open_path(&PathBuf::from("/tmp/a"), cx))
            .await;

        let error = outcome.expect_err("the opener panicked");
        assert_eq!(error.to_string(), "a background task failed");
    }

    #[gpui::test]
    async fn a_pool_override_puts_the_call_on_the_test_executor(cx: &mut TestAppContext) {
        let (probe, mut seen) = ProbeOpener::new(false);
        cx.update(|cx| cx.set_global(PoolOverride::test_executor()));
        let jobs = cx.update(|cx| OpenerJobs::new(probe, cx));

        let outcome = cx
            .update(|cx| jobs.open_url("https://torchsnap.app/", cx))
            .await;

        assert_eq!(outcome, Ok(()));
        let thread = seen
            .try_recv()
            .expect("the opener ran before the job answered");
        assert_eq!(thread, std::thread::current().id());
    }
}
