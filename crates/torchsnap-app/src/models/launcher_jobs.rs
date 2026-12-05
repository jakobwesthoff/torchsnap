// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LauncherJobs`: the launcher's port calls that run gadget code or read
//! and decode bytes a gadget supplied.
//!
//! An action runs on a [`BlockingPool`], core's blocking pool in the app,
//! and an icon on the image pool, which has threads of its own so a
//! picture that hangs its decoder cannot hold a thread that actions
//! need. A panic in such a job comes back as a failed task instead of
//! reaching GPUI's background threads, where it would abort the process.
//!
//! The struct keeps no state a view observes, so it is not an entity. The
//! caller owns the returned tasks and decides when to drop them; a job
//! that already started runs to its end and its result is discarded.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, ImageFormat, RenderImage, Task};
use torchsnap_core::error::{Chain, SharedError};
use torchsnap_core::runtime::DecodeSource;
use torchsnap_ui::image::{DecodeRefusal, Fit, decode_box};

use crate::bridge::call::BlockingPool;
use crate::models::decode_job::{DECODE_DEADLINE, Decoded, within};
use crate::ports::launcher::{ActionSlot, EntryIcon, LauncherPort, PostAction};
use crate::shared::gadget_icon;
use crate::shared::launcher_parts::icons;

/// What loading an icon came to.
pub enum IconLoad {
    Ready(Arc<RenderImage>),
    /// The icon cannot be read or decoded, or hangs the decoder. Asking
    /// again gives the same answer.
    Failed,
    /// The image pool had no room, or the job waited in its queue until
    /// the deadline. Asking again later may work.
    Unavailable,
}

/// What decoding a picture of a gadget's view came to.
pub enum ContentLoad {
    Ready(Arc<RenderImage>),
    /// The bytes are no picture the launcher draws, a picture too large to
    /// decode, or they hang the decoder. Asking again gives the same answer.
    Failed,
    /// The image pool had no place for the decode, or it waited in the
    /// queue until the deadline. Asking again once a place frees may work.
    Unavailable,
}

#[derive(Clone)]
pub struct LauncherJobs {
    port: Arc<dyn LauncherPort>,
    pool: BlockingPool,
    decode_pool: BlockingPool,
    icon_deadline: Duration,
}

impl LauncherJobs {
    pub fn new(port: Arc<dyn LauncherPort>) -> Self {
        Self::with_pools(port, BlockingPool::Core, BlockingPool::ImageDecode)
    }

    /// Jobs of both kinds on `pool`; tests pass the test executor.
    pub fn with_pool(port: Arc<dyn LauncherPort>, pool: BlockingPool) -> Self {
        Self::with_pools(port, pool, pool)
    }

    /// Actions on `pool` and icon decodes on `decode_pool`.
    pub fn with_pools(
        port: Arc<dyn LauncherPort>,
        pool: BlockingPool,
        decode_pool: BlockingPool,
    ) -> Self {
        Self {
            port,
            pool,
            decode_pool,
            icon_deadline: DECODE_DEADLINE,
        }
    }

    /// The same jobs with an icon deadline of `deadline`.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_icon_deadline(self, deadline: Duration) -> Self {
        Self {
            icon_deadline: deadline,
            ..self
        }
    }

    /// The same jobs on GPUI's test executor.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn on_test_executor(self) -> Self {
        Self {
            pool: BlockingPool::TestExecutor,
            decode_pool: BlockingPool::TestExecutor,
            ..self
        }
    }

    /// Runs `slot` of the entry `source`/`entry_id`. A job that panicked or
    /// was lost answers with the failure the footer shows.
    pub fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
        stamp: torchsnap_core::gadgets::UserStamp,
        cx: &App,
    ) -> Task<Result<PostAction, SharedError>> {
        let port = self.port.clone();
        let (source, entry_id) = (source.to_owned(), entry_id.to_owned());
        let job = self
            .pool
            .run(cx, move || port.execute(&source, &entry_id, slot, stamp));
        cx.background_executor().spawn(async move {
            match job.await {
                Ok(outcome) => outcome,
                Err(failure) => Err(SharedError::from(failure)),
            }
        })
    }

    /// Runs `slot` of the inline view `owner`/`key` shown as `serial`, as
    /// [`execute`](Self::execute) runs a row's.
    pub fn execute_inline(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: ActionSlot,
        stamp: torchsnap_core::gadgets::UserStamp,
        cx: &App,
    ) -> Task<Result<PostAction, SharedError>> {
        let port = self.port.clone();
        let (owner, key) = (owner.to_owned(), key.to_owned());
        let job = self.pool.run(cx, move || {
            port.execute_inline(&owner, &key, serial, slot, stamp)
        });
        cx.background_executor().spawn(async move {
            match job.await {
                Ok(outcome) => outcome,
                Err(failure) => Err(SharedError::from(failure)),
            }
        })
    }

    /// The picture `bytes` of a view of the gadget `owner`, decoded to fit
    /// a box of `box_px` pixels, on the image pool in the gadget's share,
    /// with the deadline icons have. A picture that cannot be decoded is
    /// logged with its gadget.
    pub fn content_image(
        &self,
        owner: &str,
        bytes: Arc<[u8]>,
        box_px: (u32, u32),
        fit: Fit,
        cx: &App,
    ) -> Task<ContentLoad> {
        let pool = self.decode_pool;
        let job = pool.run_decode(cx, DecodeSource::Gadget(owner.to_owned()), move || {
            decode_content(&bytes, box_px, fit)
        });
        let deadline = cx.background_executor().timer(self.icon_deadline);
        let owner = owner.to_owned();
        cx.background_executor().spawn(async move {
            let outcome = within(job, deadline).await;
            if matches!(outcome, Decoded::Overran | Decoded::Unavailable) {
                pool.check_overdue();
            }
            match outcome {
                Decoded::Done(Ok(picture)) => ContentLoad::Ready(Arc::new(picture)),
                Decoded::Done(Err(why)) => {
                    log::warn!("a picture of the gadget {owner} is not drawn: {why}");
                    ContentLoad::Failed
                }
                Decoded::Failed(failure) => {
                    log::warn!(
                        "decoding a picture of the gadget {owner} failed: {}",
                        Chain(&failure)
                    );
                    ContentLoad::Failed
                }
                Decoded::Overran => {
                    log::warn!(
                        "decoding a picture of the gadget {owner} did not end; it is not decoded again"
                    );
                    ContentLoad::Failed
                }
                Decoded::Unavailable => ContentLoad::Unavailable,
            }
        })
    }

    /// The image pool's count of freed places, for a picture it refused;
    /// `None` when the decodes run elsewhere.
    pub fn places_freed(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        self.decode_pool.places_freed()
    }

    /// The icon behind `request`, read and decoded to `pixel_size` square
    /// in one job. An icon the host made itself (see
    /// `LauncherPort::is_host_icon`) runs on core's pool, any other on the
    /// image pool, with a deadline from submission on, in the share the
    /// port names for it and `owner`, the gadget whose row shows it.
    pub fn icon(
        &self,
        owner: &str,
        request: EntryIcon,
        pixel_size: u32,
        cx: &App,
    ) -> Task<IconLoad> {
        let port = self.port.clone();
        let pool = if port.is_host_icon(&request) {
            self.pool
        } else {
            self.decode_pool
        };
        let source = port.decode_source(owner, &request);
        let job = pool.run_decode(cx, source, move || {
            port.icon_bytes(&request)
                .and_then(|bytes| icons::decode_icon(&bytes, pixel_size))
                .map(Arc::new)
        });
        let deadline = cx.background_executor().timer(self.icon_deadline);
        cx.background_executor().spawn(async move {
            let outcome = within(job, deadline).await;
            if matches!(outcome, Decoded::Overran | Decoded::Unavailable) {
                // Jobs queued behind hung ones need not wait for the next
                // submit to get the turns the hung ones hold.
                pool.check_overdue();
            }
            match outcome {
                Decoded::Done(Some(image)) => IconLoad::Ready(image),
                Decoded::Done(None) => IconLoad::Failed,
                Decoded::Failed(failure) => {
                    log::warn!("loading an icon failed: {}", Chain(&failure));
                    IconLoad::Failed
                }
                Decoded::Overran => {
                    log::warn!("decoding an icon did not end; the picture is not decoded again");
                    IconLoad::Failed
                }
                Decoded::Unavailable => {
                    log::warn!("the image pool did not decode an icon in time");
                    IconLoad::Unavailable
                }
            }
        })
    }
}

/// Decodes a picture a gadget sent, whose format its first bytes tell, to
/// fit `box_px`.
fn decode_content(bytes: &[u8], box_px: (u32, u32), fit: Fit) -> Result<RenderImage, String> {
    let format = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => ImageFormat::Png,
        Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
        Ok(image::ImageFormat::Ico) => ImageFormat::Ico,
        Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
        Ok(image::ImageFormat::Gif) => ImageFormat::Gif,
        _ if gadget_icon::looks_like_svg(bytes) => ImageFormat::Svg,
        _ => return Err("the bytes are no PNG, WebP, ICO, JPEG, GIF or SVG picture".to_owned()),
    };
    decode_box(format, bytes, box_px, fit).map_err(|refusal| match refusal {
        DecodeRefusal::TooLarge => "the picture is larger than the launcher decodes".to_owned(),
        DecodeRefusal::Unsupported => "the picture's format is not decoded".to_owned(),
        DecodeRefusal::Undecodable => "the picture does not decode".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui::TestAppContext;
    use torchsnap_core::runtime::{
        DEFAULT_RUNTIME_THREAD, DecodeSource, HUNG_AFTER, IMAGE_DECODE_THREAD,
    };

    use super::*;
    use crate::bridge::call::PrivatePool;
    use crate::ports::launcher::{IconBytes, SearchHandle, SearchSink};
    use crate::test_support::gate::{Gate, HANDOVER_LIMIT};

    /// A port whose calls would fail the test if they ran.
    struct Unreachable;

    impl LauncherPort for Unreachable {
        fn search(&self, _: String, _: SearchSink) -> SearchHandle {
            unreachable!("the jobs never search")
        }

        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            unreachable!("a lost job never runs")
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            unreachable!("a lost job never runs")
        }

        fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
            unreachable!("a lost job never runs")
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
        }

        fn send(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: crate::ports::launcher::ViewInput,
            _: Option<torchsnap_core::gadgets::UserStamp>,
        ) -> Option<u64> {
            None
        }

        fn activate(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: u64,
            _: &str,
            _: ActionSlot,
            _: crate::views::activation::UserActivation,
        ) -> bool {
            false
        }

        fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

        fn close(&self, _: &crate::ports::launcher::ViewSession) {}
    }

    #[test]
    fn a_port_without_windowed_lists_ignores_the_window_a_view_asks_for() {
        let session = crate::ports::launcher::ViewSession {
            gadget: "notes".to_owned(),
            id: 1,
        };
        let window = crate::ports::launcher::ViewWindow {
            start: 0,
            count: 20,
            selected: None,
            visible: 0..10,
        };

        // The default has no result, so the call returning is the check.
        Unreachable.collection_window(&session, window);
    }

    fn lost_jobs() -> LauncherJobs {
        LauncherJobs::with_pool(Arc::new(Unreachable), BlockingPool::Failing)
    }

    #[gpui::test]
    async fn a_lost_action_answers_with_the_failure_the_footer_shows(cx: &mut TestAppContext) {
        let outcome = cx
            .update(|cx| {
                lost_jobs().execute(
                    "source",
                    "entry",
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test(),
                    cx,
                )
            })
            .await;

        let error = outcome.expect_err("the job was lost");
        assert_eq!(error.to_string(), "a background task failed");
    }

    #[gpui::test]
    async fn a_lost_inline_action_answers_with_the_failure_the_footer_shows(
        cx: &mut TestAppContext,
    ) {
        let outcome = cx
            .update(|cx| {
                lost_jobs().execute_inline(
                    "calculator",
                    "result",
                    1,
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test(),
                    cx,
                )
            })
            .await;

        let error = outcome.expect_err("the job was lost");
        assert_eq!(error.to_string(), "a background task failed");
    }

    #[gpui::test]
    async fn an_inline_action_runs_on_the_core_pool_and_answers_with_the_ports_outcome(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (gate, _arrivals) = Gate::new();
        let port = HungIcons::new(gate);
        let jobs = LauncherJobs::new(port.clone());

        let outcome = cx
            .update(|cx| {
                jobs.execute_inline(
                    "calculator",
                    "result",
                    1,
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test(),
                    cx,
                )
            })
            .await;

        assert_eq!(outcome.expect("the action ran"), PostAction::Dismiss);
        let action_thread = port.action_thread.lock().expect("no panic holds the lock");
        assert_eq!(action_thread.as_deref(), Some(DEFAULT_RUNTIME_THREAD));
    }

    #[gpui::test]
    async fn a_lost_icon_job_answers_with_no_icon(cx: &mut TestAppContext) {
        let icon = EntryIcon::AssetIcon("app.png".into());

        let image = cx.update(|cx| lost_jobs().icon("g", icon, 32, cx)).await;

        assert!(matches!(image, IconLoad::Failed));
    }

    // ---------------------------------------------------------
    // The image pool
    // ---------------------------------------------------------

    /// A port whose icon reads stand for a decoder that never returns:
    /// each waits at the gate.
    struct HungIcons {
        gate: Arc<Gate>,
        icon_reads: AtomicUsize,
        icon_thread: Mutex<Option<String>>,
        action_thread: Mutex<Option<String>>,
    }

    impl HungIcons {
        fn new(gate: Arc<Gate>) -> Arc<Self> {
            Arc::new(Self {
                gate,
                icon_reads: AtomicUsize::new(0),
                icon_thread: Mutex::new(None),
                action_thread: Mutex::new(None),
            })
        }
    }

    impl LauncherPort for HungIcons {
        fn search(&self, _: String, _: SearchSink) -> SearchHandle {
            unreachable!("the jobs never search")
        }

        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            *self.action_thread.lock().expect("no panic holds the lock") =
                std::thread::current().name().map(str::to_owned);
            Ok(PostAction::KeepOpen)
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            *self.action_thread.lock().expect("no panic holds the lock") =
                std::thread::current().name().map(str::to_owned);
            Ok(PostAction::Dismiss)
        }

        fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
            self.icon_reads.fetch_add(1, Ordering::SeqCst);
            *self.icon_thread.lock().expect("no panic holds the lock") =
                std::thread::current().name().map(str::to_owned);
            if self.is_host_icon(icon) {
                return Some(IconBytes {
                    format: crate::ports::launcher::IconFormat::Png,
                    bytes: png(16),
                });
            }
            self.gate.pass();
            None
        }

        fn is_host_icon(&self, icon: &EntryIcon) -> bool {
            matches!(icon, EntryIcon::AssetIcon(path) if path.starts_with("host"))
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
        }

        fn send(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: crate::ports::launcher::ViewInput,
            _: Option<torchsnap_core::gadgets::UserStamp>,
        ) -> Option<u64> {
            None
        }

        fn activate(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: u64,
            _: &str,
            _: ActionSlot,
            _: crate::views::activation::UserActivation,
        ) -> bool {
            false
        }

        fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

        fn close(&self, _: &crate::ports::launcher::ViewSession) {}
    }

    fn png(edge: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(edge, edge, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");
        bytes
    }

    fn request(n: u32) -> EntryIcon {
        EntryIcon::AssetIcon(format!("icon-{n}.png").into())
    }

    fn icon(path: &str) -> EntryIcon {
        EntryIcon::AssetIcon(path.into())
    }

    /// Holds the threads of `pool` and the room it has left, so that no
    /// further job gets a thread.
    fn fill(pool: PrivatePool, gate: &Arc<Gate>) -> Vec<torchsnap_core::runtime::PoolJob<()>> {
        (0..torchsnap_core::runtime::MAX_PENDING)
            .map(|_| {
                let gate = gate.clone();
                pool.pool()
                    .spawn(move || gate.pass())
                    .expect("the pool has room")
            })
            .collect()
    }

    #[gpui::test]
    async fn an_icon_decodes_on_the_image_pool_and_an_action_runs_on_the_core_pool(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (gate, _arrivals) = Gate::new();
        gate.open();
        let port = HungIcons::new(gate);
        let jobs = LauncherJobs::new(port.clone());

        cx.update(|cx| jobs.icon("g1", request(1), 36, cx)).await;
        let action = cx
            .update(|cx| {
                jobs.execute(
                    "source",
                    "entry",
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test(),
                    cx,
                )
            })
            .await;

        action.expect("the action ran");
        let icon_thread = port.icon_thread.lock().expect("no panic holds the lock");
        assert_eq!(icon_thread.as_deref(), Some(IMAGE_DECODE_THREAD));
        let action_thread = port.action_thread.lock().expect("no panic holds the lock");
        assert_eq!(action_thread.as_deref(), Some(DEFAULT_RUNTIME_THREAD));
    }

    /// The core pool is tokio's, up to 512 threads wide, so this test
    /// passes with icons on the core pool too: it shows the actions do not
    /// depend on the image pool. The routing itself is pinned by the
    /// thread-name test above.
    #[gpui::test]
    async fn an_action_still_runs_while_two_icon_decodes_hang(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (gate, arrivals) = Gate::new();
        let port = HungIcons::new(gate.clone());
        let jobs = LauncherJobs::with_pools(
            port,
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(PrivatePool::new(2)),
        );
        let first = cx.update(|cx| jobs.icon("g1", request(1), 36, cx));
        let second = cx.update(|cx| jobs.icon("g2", request(2), 36, cx));
        arrivals.wait(2);

        let action = cx
            .update(|cx| {
                jobs.execute(
                    "source",
                    "entry",
                    ActionSlot::Primary,
                    crate::interaction::stamp_for_test(),
                    cx,
                )
            })
            .await;

        action.expect("the action ran while both decodes hung");
        gate.open();
        assert!(matches!(first.await, IconLoad::Failed));
        assert!(matches!(second.await, IconLoad::Failed));
    }

    #[gpui::test]
    async fn an_installed_app_icon_still_loads_while_two_image_decodes_hang(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (gate, arrivals) = Gate::new();
        let port = HungIcons::new(gate.clone());
        let jobs = LauncherJobs::with_pools(
            port,
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(PrivatePool::new(2)),
        );
        let first = cx.update(|cx| jobs.icon("g1", request(1), 36, cx));
        let second = cx.update(|cx| jobs.icon("g2", request(2), 36, cx));
        arrivals.wait(2);

        let app_icon = cx
            .update(|cx| jobs.icon("g", EntryIcon::AssetIcon("host/app.png".into()), 36, cx))
            .await;

        assert!(
            matches!(app_icon, IconLoad::Ready(_)),
            "the app icon waits for the pool"
        );
        gate.open();
        first.await;
        second.await;
    }

    #[gpui::test]
    async fn an_icon_queued_behind_hung_decodes_falls_back_at_the_deadline_and_never_runs(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (gate, arrivals) = Gate::new();
        let port = HungIcons::new(gate.clone());
        let private = PrivatePool::new(2);
        // A deadline real time cannot reach: the test moves the clock.
        let jobs = LauncherJobs::with_pools(
            port.clone(),
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(private),
        )
        .with_icon_deadline(Duration::from_secs(3600));
        let first = cx.update(|cx| jobs.icon("g1", request(1), 36, cx));
        let second = cx.update(|cx| jobs.icon("g2", request(2), 36, cx));
        arrivals.wait(2);
        let third = cx.update(|cx| jobs.icon("g3", request(3), 36, cx));

        cx.executor().advance_clock(Duration::from_secs(3601));

        assert!(
            matches!(third.await, IconLoad::Unavailable),
            "a job that only waited may be asked for again"
        );
        assert!(
            matches!(first.await, IconLoad::Failed),
            "a decode that started and did not end is not asked for again"
        );
        assert!(matches!(second.await, IconLoad::Failed));
        gate.open();
        // No job is left in the pool: a queued one that was not cancelled has run.
        private.wait_idle();
        assert_eq!(port.icon_reads.load(Ordering::SeqCst), 2);
    }

    #[gpui::test]
    async fn dropping_the_task_of_a_queued_icon_cancels_its_decode(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (gate, arrivals) = Gate::new();
        let port = HungIcons::new(gate.clone());
        let private = PrivatePool::new(2);
        let jobs = LauncherJobs::with_pools(
            port.clone(),
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(private),
        );
        let first = cx.update(|cx| jobs.icon("g1", request(1), 36, cx));
        let second = cx.update(|cx| jobs.icon("g2", request(2), 36, cx));
        arrivals.wait(2);
        let third = cx.update(|cx| jobs.icon("g3", request(3), 36, cx));

        drop(third);
        // A dropped GPUI task releases its future when the executor next
        // runs, and that is what cancels the pool job.
        cx.run_until_parked();
        gate.open();
        first.await;
        second.await;
        private.wait_idle();

        assert_eq!(port.icon_reads.load(Ordering::SeqCst), 2);
    }

    #[gpui::test]
    async fn a_full_image_pool_answers_with_no_icon_at_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (hold, _held) = Gate::new();
        let (gate, _arrivals) = Gate::new();
        let port = HungIcons::new(gate);
        let private = PrivatePool::new(2);
        let held = fill(private, &hold);
        let jobs = LauncherJobs::with_pools(
            port.clone(),
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(private),
        );

        let image = cx.update(|cx| jobs.icon("g1", request(1), 36, cx)).await;

        hold.open();
        for job in held {
            job.await.expect("the held job ends");
        }
        assert!(matches!(image, IconLoad::Unavailable));
        assert_eq!(port.icon_reads.load(Ordering::SeqCst), 0);
    }

    #[gpui::test]
    async fn an_icon_that_started_a_moment_before_the_deadline_is_asked_for_again(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (gate, arrivals) = Gate::new();
        let port = HungIcons::new(gate.clone());
        // A pool that needs an hour of running to call a job hanging.
        let private = PrivatePool::with_start_grace(2, Duration::from_secs(3600));
        let jobs = LauncherJobs::with_pools(
            port,
            BlockingPool::Core,
            BlockingPool::ImageDecodeOn(private),
        )
        .with_icon_deadline(Duration::from_secs(3600));
        let slow = cx.update(|cx| jobs.icon("g1", request(1), 36, cx));
        arrivals.wait(1);

        cx.executor().advance_clock(Duration::from_secs(3601));

        assert!(
            matches!(slow.await, IconLoad::Unavailable),
            "a job that only just started may be a good picture"
        );
        gate.open();
        private.wait_idle();
    }

    // ---------------------------------------------------------
    // Hung decodes hand their turns on
    // ---------------------------------------------------------

    /// A port whose icons below `hang/` wait at `hang` and whose other
    /// icons pass `quick`, which the test opens, and answer at once.
    struct SomeHung {
        hang: Arc<Gate>,
        quick: Arc<Gate>,
        hung_reads: AtomicUsize,
    }

    impl LauncherPort for SomeHung {
        fn search(&self, _: String, _: SearchSink) -> SearchHandle {
            unreachable!("the jobs never search")
        }

        fn execute(
            &self,
            _: &str,
            _: &str,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            unreachable!("the tests run no action")
        }

        fn execute_inline(
            &self,
            _: &str,
            _: &str,
            _: u64,
            _: ActionSlot,
            _: torchsnap_core::gadgets::UserStamp,
        ) -> Result<PostAction, SharedError> {
            unreachable!("the tests run no action")
        }

        fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
            let EntryIcon::AssetIcon(path) = icon else {
                return None;
            };
            if path.starts_with("hang") {
                self.hung_reads.fetch_add(1, Ordering::SeqCst);
                self.hang.pass();
                return None;
            }
            self.quick.pass();
            Some(IconBytes {
                format: crate::ports::launcher::IconFormat::Png,
                bytes: png(16),
            })
        }

        // A test port opens no view.
        fn open_view(
            &self,
            _: crate::ports::launcher::OpenViewRequest,
            _: crate::ports::launcher::ViewSink,
        ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::ViewRefused>
        {
            Err(crate::ports::launcher::ViewRefused::Closed)
        }

        fn send(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: crate::ports::launcher::ViewInput,
            _: Option<torchsnap_core::gadgets::UserStamp>,
        ) -> Option<u64> {
            None
        }

        fn activate(
            &self,
            _: &crate::ports::launcher::ViewSession,
            _: u64,
            _: &str,
            _: ActionSlot,
            _: crate::views::activation::UserActivation,
        ) -> bool {
            false
        }

        fn report_painted(&self, _: &crate::ports::launcher::ViewSession, _: u64) {}

        fn close(&self, _: &crate::ports::launcher::ViewSession) {}
    }

    /// The pool's only turn is held by gadget A's hung decode and gadget
    /// B's icon waits for it. A's deadline passes first: A's waiter has
    /// the pool judge its jobs, A's decode has run past `HUNG_AFTER`, so B
    /// gets the turn, and A's next icon decodes in A's other place.
    #[gpui::test]
    async fn a_hung_icon_decode_of_one_gadget_does_not_delay_anothers_or_its_next_icon(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (hang, hung_arrivals) = Gate::new();
        let (quick, quick_arrivals) = Gate::new();
        quick.open();
        let port = Arc::new(SomeHung {
            hang: hang.clone(),
            quick,
            hung_reads: AtomicUsize::new(0),
        });
        let (private, clock) = PrivatePool::on_manual_clock(1);
        let jobs = |deadline: u64| {
            LauncherJobs::with_pools(
                port.clone(),
                BlockingPool::Core,
                BlockingPool::ImageDecodeOn(private),
            )
            .with_icon_deadline(Duration::from_secs(deadline))
        };
        let (jobs_a, jobs_b) = (jobs(10), jobs(3600));
        let hung = cx.update(|cx| jobs_a.icon("gadget-a", icon("hang/1.png"), 36, cx));
        hung_arrivals.wait(1);
        let other = cx.update(|cx| jobs_b.icon("gadget-b", icon("b.png"), 36, cx));

        clock.advance(HUNG_AFTER + Duration::from_secs(1));
        cx.executor().advance_clock(Duration::from_secs(11));

        assert!(matches!(hung.await, IconLoad::Failed));
        // B never getting the turn fails here, before A's gate would let
        // A end by itself.
        quick_arrivals.wait_within(1, HANDOVER_LIMIT);
        assert!(matches!(other.await, IconLoad::Ready(_)));
        let again = cx
            .update(|cx| jobs_a.icon("gadget-a", icon("a.png"), 36, cx))
            .await;
        assert!(
            matches!(again, IconLoad::Ready(_)),
            "gadget A's other place did not take its next icon"
        );
        assert_eq!(port.hung_reads.load(Ordering::SeqCst), 1);
        hang.open();
        private.wait_idle();
    }

    /// An icon that waited in the queue until its deadline has the pool
    /// judge its jobs: the hung decode that held the only turn gives it to
    /// the next queued job.
    #[gpui::test]
    async fn an_icon_that_waited_past_its_deadline_hands_on_the_turn_of_a_hung_decode(
        cx: &mut TestAppContext,
    ) {
        cx.executor().allow_parking();
        let (hang, hung_arrivals) = Gate::new();
        let (quick, _quick_arrivals) = Gate::new();
        quick.open();
        let port = Arc::new(SomeHung {
            hang: hang.clone(),
            quick,
            hung_reads: AtomicUsize::new(0),
        });
        let (private, clock) = PrivatePool::on_manual_clock(1);
        let jobs = |deadline: u64| {
            LauncherJobs::with_pools(
                port.clone(),
                BlockingPool::Core,
                BlockingPool::ImageDecodeOn(private),
            )
            .with_icon_deadline(Duration::from_secs(deadline))
        };
        let (jobs_long, jobs_short) = (jobs(3600), jobs(10));
        let hung = cx.update(|cx| jobs_long.icon("gadget-a", icon("hang/1.png"), 36, cx));
        hung_arrivals.wait(1);
        let (next, next_arrivals) = Gate::new();
        next.open();
        let queued = private
            .pool()
            .spawn_for(DecodeSource::Website("c.example".to_owned()), move || {
                next.pass();
            })
            .expect("the pool has room");
        let waiting = cx.update(|cx| jobs_short.icon("gadget-b", icon("b.png"), 36, cx));

        clock.advance(HUNG_AFTER + Duration::from_secs(1));
        cx.executor().advance_clock(Duration::from_secs(11));

        assert!(matches!(waiting.await, IconLoad::Unavailable));
        next_arrivals.wait_within(1, HANDOVER_LIMIT);
        hang.open();
        queued.await.expect("the queued job ends");
        assert!(matches!(hung.await, IconLoad::Failed));
        private.wait_idle();
    }

    // ---------------------------------------------------------
    // Pictures of a gadget's view
    // ---------------------------------------------------------

    /// `edge` square pixels of one colour, encoded as `format`.
    fn picture(format: image::ImageFormat, edge: u32) -> Vec<u8> {
        let rgba = image::RgbaImage::from_pixel(edge, edge, image::Rgba([10, 20, 30, 255]));
        // JPEG has no alpha channel.
        let image = match format {
            image::ImageFormat::Jpeg => {
                image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).into_rgb8())
            }
            _ => image::DynamicImage::ImageRgba8(rgba),
        };
        let mut bytes = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encoding to memory cannot fail");
        bytes
    }

    fn size_of_decoded(image: &RenderImage) -> (i32, i32) {
        let size = image.size(0);
        (size.width.0, size.height.0)
    }

    #[test]
    fn every_raster_format_a_gadget_may_send_is_decoded_by_its_first_bytes() {
        for format in [
            image::ImageFormat::Png,
            image::ImageFormat::WebP,
            image::ImageFormat::Ico,
            image::ImageFormat::Jpeg,
            image::ImageFormat::Gif,
        ] {
            let bytes = picture(format, 4);

            let decoded = decode_content(&bytes, (8, 8), Fit::Contain)
                .unwrap_or_else(|why| panic!("{format:?} did not decode: {why}"));

            assert_eq!(size_of_decoded(&decoded), (4, 4), "{format:?}");
        }
    }

    #[test]
    fn an_svg_picture_is_decoded_into_its_box() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#;

        let decoded = decode_content(svg, (8, 8), Fit::Contain).expect("the drawing decodes");

        assert_eq!(size_of_decoded(&decoded), (8, 8));
    }

    #[test]
    fn bytes_that_are_no_picture_are_named_in_the_refusal() {
        assert_eq!(
            decode_content(b"no picture", (8, 8), Fit::Contain).err(),
            Some("the bytes are no PNG, WebP, ICO, JPEG, GIF or SVG picture".to_owned())
        );
    }

    #[test]
    fn a_picture_wider_than_the_launcher_decodes_is_refused_as_too_large() {
        let width = torchsnap_ui::image::MAX_DECODE_SIDE + 1;
        let wide = image::RgbaImage::from_pixel(width, 1, image::Rgba([1, 2, 3, 255]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(wide)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoding to memory cannot fail");

        assert_eq!(
            decode_content(&bytes, (8, 8), Fit::Contain).err(),
            Some("the picture is larger than the launcher decodes".to_owned())
        );
    }

    #[test]
    fn a_picture_cut_off_after_its_header_is_refused_as_undecodable() {
        let whole = picture(image::ImageFormat::Png, 4);
        let cut = &whole[..whole.len() / 2];

        assert_eq!(
            decode_content(cut, (8, 8), Fit::Contain).err(),
            Some("the picture does not decode".to_owned())
        );
    }

    #[gpui::test]
    async fn a_lost_picture_job_fails_with_a_warning_naming_the_gadget(cx: &mut TestAppContext) {
        let bytes: Arc<[u8]> = Arc::from(picture(image::ImageFormat::Png, 4));
        let jobs = lost_jobs();
        let task = cx.update(|cx| jobs.content_image("notes", bytes, (8, 8), Fit::Contain, cx));

        let records = crate::test_support::log_capture::logged_during(|| cx.run_until_parked());

        assert!(matches!(task.await, ContentLoad::Failed));
        let warnings: Vec<&str> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("decoding a picture of the gadget notes failed"),
            "{warnings:?}"
        );
        assert!(
            warnings[0].contains("a background task failed"),
            "{warnings:?}"
        );
    }
}
