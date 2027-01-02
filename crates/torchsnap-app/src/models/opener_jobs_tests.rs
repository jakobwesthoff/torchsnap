// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use futures::StreamExt as _;
use gpui::TestAppContext;
use torchsnap_platform::PlatformError;
use torchsnap_platform::fake::Fake;

use super::*;
use crate::test_support::probe_opener::ProbeOpener;

fn on_test_executor(fake: &Fake) -> OpenerJobs {
    OpenerJobs::with_pool(fake.platform().opener, BlockingPool::TEST_EXECUTOR)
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
                .starts_with("Could not open https://torchsnap.app/: ")
    }));
}

#[gpui::test]
async fn a_lost_job_never_calls_the_opener_and_is_logged(cx: &mut TestAppContext) {
    let fake = Fake::new();
    let jobs = OpenerJobs::with_pool(fake.platform().opener, BlockingPool::FAILING);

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
            .any(|record| { record.message == "Could not show /tmp/a: a background task failed" })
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

// ---- the bound on the wait for the system ----

/// An opener that keeps the limit of each call and answers `Ok`.
#[derive(Default)]
struct LimitRecorder {
    limits: Mutex<Vec<OpenLimit>>,
}

impl LimitRecorder {
    fn record(&self, limit: &OpenLimit) -> PlatformResult<()> {
        self.limits
            .lock()
            .expect("the recorder is not poisoned")
            .push(limit.clone());
        Ok(())
    }

    fn only_limit(&self) -> OpenLimit {
        let limits = self.limits.lock().expect("the recorder is not poisoned");
        assert_eq!(limits.len(), 1, "one open reached the opener");
        limits[0].clone()
    }
}

impl Opener for LimitRecorder {
    fn open_url(&self, _: &str, limit: &OpenLimit) -> PlatformResult<()> {
        self.record(limit)
    }

    fn open_path(&self, _: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        self.record(limit)
    }

    fn reveal_path(&self, _: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        self.record(limit)
    }
}

/// Starts `open` on the `Deferred` pool, runs its job a moment later
/// and checks that the open waits for the system at most `OPEN_TIMEOUT`
/// from the start of the job. The lower bound says the time between
/// the click and the job does not count.
async fn assert_waits_at_most_open_wait(
    cx: &mut TestAppContext,
    open: impl FnOnce(&OpenerJobs, &App) -> Task<Result<(), SharedError>>,
) {
    let recorder = Arc::new(LimitRecorder::default());
    let jobs = OpenerJobs::with_pool(recorder.clone(), BlockingPool::DEFERRED);

    let task = cx.update(|cx| open(&jobs, cx));
    let started = Instant::now();
    crate::test_support::pools::run_deferred_jobs();
    let ended = Instant::now();

    assert_eq!(task.await, Ok(()));
    let limit = recorder.only_limit();
    assert!(limit.cancel.is_none(), "nothing cancels the open");
    let deadline = limit.deadline.expect("the open has a deadline");
    assert!(
        started + OPEN_TIMEOUT <= deadline && deadline <= ended + OPEN_TIMEOUT,
        "the deadline is OPEN_TIMEOUT after the job started"
    );
}

#[gpui::test]
async fn a_link_waits_for_the_system_at_most_open_wait(cx: &mut TestAppContext) {
    assert_waits_at_most_open_wait(cx, |jobs, cx| {
        jobs.open_url("https://torchsnap.app/docs", cx)
    })
    .await;
}

#[gpui::test]
async fn a_file_to_open_waits_for_the_system_at_most_open_wait(cx: &mut TestAppContext) {
    assert_waits_at_most_open_wait(cx, |jobs, cx| {
        jobs.open_path(Path::new("/tmp/notices.txt"), cx)
    })
    .await;
}

#[gpui::test]
async fn a_file_to_reveal_waits_for_the_system_at_most_open_wait(cx: &mut TestAppContext) {
    assert_waits_at_most_open_wait(cx, |jobs, cx| {
        jobs.reveal_path(Path::new("/tmp/settings.json"), cx)
    })
    .await;
}

#[gpui::test]
async fn a_nearest_reveal_waits_for_the_system_at_most_open_wait(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let missing = dir.path().join("Torchsnap/torchsnap.log");

    assert_waits_at_most_open_wait(cx, |jobs, cx| jobs.reveal_nearest(&missing, cx)).await;
}

/// An opener whose first call waits until the test lets it go, and
/// whose later calls answer at once and note whether the first one
/// was still waiting.
struct HeldFirstOpen {
    calls: AtomicUsize,
    first_held: AtomicBool,
    later_saw_first_held: AtomicBool,
    started: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Opener for HeldFirstOpen {
    #[expect(
        clippy::disallowed_methods,
        reason = "the held open stands for open(1) blocking a pool thread; the guard keeps a failing test from hanging"
    )]
    fn open_url(&self, _: &str, _: &OpenLimit) -> PlatformResult<()> {
        if self.calls.fetch_add(1, Ordering::SeqCst) > 0 {
            let held = self.first_held.load(Ordering::SeqCst);
            self.later_saw_first_held.store(held, Ordering::SeqCst);
            return Ok(());
        }
        self.first_held.store(true, Ordering::SeqCst);
        torchsnap_base::best_effort::discard(self.started.send(()), "the test may be done");
        let release = self.release.lock().expect("the gate is not poisoned");
        torchsnap_base::best_effort::discard(
            release.recv_timeout(Duration::from_secs(10)),
            "a test that failed lets the open go by the guard",
        );
        self.first_held.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn open_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        Ok(())
    }

    fn reveal_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        Ok(())
    }
}

#[gpui::test]
async fn a_second_open_answers_while_the_first_one_waits(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (started_tx, started) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let opener = Arc::new(HeldFirstOpen {
        calls: AtomicUsize::new(0),
        first_held: AtomicBool::new(false),
        later_saw_first_held: AtomicBool::new(false),
        started: started_tx,
        release: Mutex::new(release_rx),
    });
    let jobs = OpenerJobs::with_pool(opener.clone(), BlockingPool::Core);

    let first = cx.update(|cx| jobs.open_url("https://torchsnap.app/held", cx));
    wait_for(&started);
    let second = cx
        .update(|cx| jobs.open_url("https://torchsnap.app/next", cx))
        .await;

    assert_eq!(second, Ok(()));
    assert!(
        opener.later_saw_first_held.load(Ordering::SeqCst),
        "the second open ran while the first one still waited"
    );
    release
        .send(())
        .expect("the opener the test holds keeps the gate's receiver");
    assert_eq!(first.await, Ok(()));
}

#[expect(
    clippy::disallowed_methods,
    reason = "waits for a pool thread with a guard so a failing test ends"
)]
fn wait_for(started: &mpsc::Receiver<()>) {
    started
        .recv_timeout(Duration::from_secs(10))
        .expect("the first open reached the opener");
}

#[gpui::test]
async fn the_app_pool_puts_the_call_on_the_test_executor(cx: &mut TestAppContext) {
    let (probe, mut seen) = ProbeOpener::new(false);
    cx.update(crate::test_support::app::on_test_executor);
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

/// An opener whose failure names the address it was given, as the system's
/// opener does with the command it ran.
struct EchoingOpener;

impl Opener for EchoingOpener {
    fn open_url(&self, url: &str, _: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::failed(
            "open the URL",
            format!("no handler for {url}"),
        ))
    }

    fn open_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        Ok(())
    }

    fn reveal_path(&self, _: &Path, _: &OpenLimit) -> PlatformResult<()> {
        Ok(())
    }
}

#[gpui::test]
async fn a_failed_open_is_recorded_with_its_cause_and_without_the_query(cx: &mut TestAppContext) {
    let jobs = OpenerJobs::with_pool(Arc::new(EchoingOpener), BlockingPool::TEST_EXECUTOR);

    let mut task = None;
    let records = crate::test_support::log_capture::logged_during(|| {
        task = Some(cx.update(|cx| jobs.open_url("https://torchsnap.app/docs?token=secret", cx)));
        cx.run_until_parked();
    });
    task.expect("the call started")
        .await
        .expect_err("the opener refuses");

    let warning = records
        .iter()
        .find(|record| record.level == log::Level::Warn)
        .expect("the failure is recorded");
    assert!(
        warning
            .message
            .starts_with("Could not open https://torchsnap.app/docs: ")
            && warning
                .message
                .contains("no handler for https://torchsnap.app/docs"),
        "{}",
        warning.message
    );
    assert!(!format!("{records:?}").contains("secret"), "{records:?}");
}
