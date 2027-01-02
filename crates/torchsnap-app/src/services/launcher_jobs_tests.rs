// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::{address, gid};
use std::sync::atomic::{AtomicUsize, Ordering};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::TestAppContext;
use torchsnap_base::runtime::{DEFAULT_RUNTIME_THREAD, IMAGE_DECODE_THREAD};
use torchsnap_gadget_services::images::image_pool::{DecodeSource, HUNG_THRESHOLD};

use super::*;
use crate::ports::launcher::IconBytes;
use crate::test_support::gate::{Gate, HANDOVER_TIMEOUT};
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::log_capture::logged_during;
use crate::test_support::pools::PrivatePool;
use torchsnap_base::console::urls_without_secrets;

/// Jobs of a pool that loses each of them, over a port whose calls would
/// fail the test if they ran.
fn lost_jobs() -> LauncherJobs {
    let port = FakeLauncher::default()
        .executing(|_| unreachable!("a lost job never runs"))
        .executing_inline(|_| unreachable!("a lost job never runs"))
        .reading_icons(|_| unreachable!("a lost job never runs"));
    LauncherJobs::with_pool(Arc::new(port), BlockingPool::FAILING)
}

#[gpui::test]
async fn a_lost_action_answers_with_the_failure_the_footer_shows(cx: &mut TestAppContext) {
    let outcome = cx
        .update(|cx| {
            lost_jobs().execute(
                &address("source", "entry"),
                Slot::Primary,
                crate::test_support::interaction::stamp(),
                cx,
            )
        })
        .await;

    let error = outcome.expect_err("the job was lost");
    assert_eq!(
        error.to_string(),
        "Could not run the action: a background task failed"
    );
}

#[gpui::test]
async fn a_lost_inline_action_answers_with_the_failure_the_footer_shows(cx: &mut TestAppContext) {
    let outcome = cx
        .update(|cx| {
            lost_jobs().execute_inline(
                &gid("app-torchsnap-calculator"),
                "result",
                1,
                Slot::Primary,
                crate::test_support::interaction::stamp(),
                cx,
            )
        })
        .await;

    let error = outcome.expect_err("the job was lost");
    assert_eq!(
        error.to_string(),
        "Could not run the action: a background task failed"
    );
}

/// The host never heard of a lost action, so nobody else can record it. The
/// id of an entry can be the address it opens.
#[gpui::test]
fn a_lost_action_is_logged_once_with_its_entry_and_no_secret_of_it(cx: &mut TestAppContext) {
    let stamp = crate::test_support::interaction::stamp();
    let records = logged_during(|| {
        cx.update(|cx| {
            let bookmark = address("bookmarks", "https://example.com/?token=abc");
            let jobs = lost_jobs();
            jobs.execute(&bookmark, Slot::Primary, stamp, cx).detach();
            jobs.execute_inline(&gid("calculator"), "result", 1, Slot::Primary, stamp, cx)
                .detach();
        });
        cx.run_until_parked();
    });

    let mut lost: Vec<_> = records
        .iter()
        .map(|record| {
            (
                record.level,
                record.field("gadget"),
                record.message.as_str(),
            )
        })
        .collect();
    lost.sort_by_key(|(_, gadget, _)| *gadget);
    let reason = "a background task failed";
    let entry = urls_without_secrets("https://example.com/?token=abc");
    assert!(!entry.contains("abc"), "{entry}");
    assert_eq!(
        lost,
        [
            (
                log::Level::Warn,
                "bookmarks",
                format!("Could not run an action of {entry}: {reason}").as_str()
            ),
            (
                log::Level::Warn,
                "calculator",
                format!("Could not run an action of result: {reason}").as_str()
            ),
        ]
    );
}

/// The host records the failures it answers with.
#[gpui::test]
fn a_failure_the_port_answers_with_is_not_logged_again(cx: &mut TestAppContext) {
    let port = FakeLauncher::default().executing(|_| Err(SharedError::msg("boom")));
    let jobs = LauncherJobs::new(Arc::new(port)).on_test_executor();
    let stamp = crate::test_support::interaction::stamp();
    let records = logged_during(|| {
        cx.update(|cx| {
            jobs.execute(&address("source", "entry"), Slot::Primary, stamp, cx)
                .detach();
        });
        cx.run_until_parked();
    });

    assert!(records.is_empty(), "{records:?}");
}

#[gpui::test]
async fn an_inline_action_runs_on_the_core_pool_and_answers_with_the_ports_outcome(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (gate, _arrivals) = Gate::new();
    let port = hung_icons(gate);
    let jobs = LauncherJobs::new(port.clone());

    let outcome = cx
        .update(|cx| {
            jobs.execute_inline(
                &gid("app-torchsnap-calculator"),
                "result",
                1,
                Slot::Primary,
                crate::test_support::interaction::stamp(),
                cx,
            )
        })
        .await;

    assert_eq!(outcome.expect("the action ran"), ActionAnswer::Dismiss);
    assert_eq!(
        port.action_threads(),
        [Some(DEFAULT_RUNTIME_THREAD.to_owned())]
    );
}

#[gpui::test]
async fn a_lost_icon_job_answers_with_no_icon(cx: &mut TestAppContext) {
    let icon = icon_file("app.png");

    let image = cx
        .update(|cx| lost_jobs().icon(&gid("g"), icon, 32, cx))
        .await;

    assert!(matches!(image, IconLoad::Failed));
}

// ---------------------------------------------------------
// The image pool
// ---------------------------------------------------------

/// A port whose icon reads stand for a decoder that never returns: each
/// waits at the gate.
fn hung_icons(gate: Arc<Gate>) -> Arc<FakeLauncher> {
    let port = FakeLauncher::default()
        .executing_inline(|_| Ok(ActionAnswer::Dismiss))
        .reading_icons(move |icon| {
            if matches!(icon, EntryIcon::Cached(_)) {
                return Some(IconBytes {
                    format: crate::ports::launcher::IconFormat::Png,
                    bytes: png(16),
                });
            }
            gate.pass();
            None
        });
    Arc::new(port)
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

/// A picture whose file a gadget chose.
fn icon_file(path: &str) -> EntryIcon {
    crate::test_support::icons::app_icon(std::path::Path::new(path))
}

fn request(n: u32) -> EntryIcon {
    icon_file(&format!("icon-{n}.png"))
}

fn icon(path: &str) -> EntryIcon {
    icon_file(path)
}

/// Holds the threads of `pool` and the room it has left, so that no
/// further job gets a thread.
fn fill(
    pool: PrivatePool,
    gate: &Arc<Gate>,
) -> Vec<torchsnap_gadget_services::images::image_pool::PoolJob<()>> {
    (0..torchsnap_gadget_services::images::image_pool::MAX_PENDING)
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
    let port = hung_icons(gate);
    let jobs = LauncherJobs::new(port.clone());

    cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx))
        .await;
    let action = cx
        .update(|cx| {
            jobs.execute(
                &address("source", "entry"),
                Slot::Primary,
                crate::test_support::interaction::stamp(),
                cx,
            )
        })
        .await;

    action.expect("the action ran");
    assert_eq!(
        port.icon_read_threads(),
        [Some(IMAGE_DECODE_THREAD.to_owned())]
    );
    assert_eq!(
        port.action_threads(),
        [Some(DEFAULT_RUNTIME_THREAD.to_owned())]
    );
}

/// The core pool is tokio's, up to 512 threads wide, so this test
/// passes with icons on the core pool too: it shows the actions do not
/// depend on the image pool. The routing itself is pinned by the
/// thread-name test above.
#[gpui::test]
async fn an_action_still_runs_while_two_icon_decodes_hang(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (gate, arrivals) = Gate::new();
    let port = hung_icons(gate.clone());
    let jobs = LauncherJobs::with_pools(port, BlockingPool::Core, PrivatePool::new(2).blocking());
    let first = cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx));
    let second = cx.update(|cx| jobs.icon(&gid("g2"), request(2), 36, cx));
    arrivals.wait(2);

    let action = cx
        .update(|cx| {
            jobs.execute(
                &address("source", "entry"),
                Slot::Primary,
                crate::test_support::interaction::stamp(),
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
async fn an_installed_app_icon_still_loads_while_two_image_decodes_hang(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temp dir");
    cx.executor().allow_parking();
    let (gate, arrivals) = Gate::new();
    let port = hung_icons(gate.clone());
    let jobs = LauncherJobs::with_pools(port, BlockingPool::Core, PrivatePool::new(2).blocking());
    let first = cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx));
    let second = cx.update(|cx| jobs.icon(&gid("g2"), request(2), 36, cx));
    arrivals.wait(2);

    let app_icon = cx
        .update(|cx| {
            jobs.icon(
                &gid("g"),
                crate::test_support::icons::cached_icon(dir.path()),
                36,
                cx,
            )
        })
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
    let port = hung_icons(gate.clone());
    let private = PrivatePool::new(2);
    // A deadline real time cannot reach: the test moves the clock.
    let jobs = LauncherJobs::with_pools(port.clone(), BlockingPool::Core, private.blocking())
        .with_icon_deadline(Duration::from_secs(3600));
    let first = cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx));
    let second = cx.update(|cx| jobs.icon(&gid("g2"), request(2), 36, cx));
    arrivals.wait(2);
    let third = cx.update(|cx| jobs.icon(&gid("g3"), request(3), 36, cx));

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
    assert_eq!(port.icon_reads(), 2);
}

#[gpui::test]
async fn dropping_the_task_of_a_queued_icon_cancels_its_decode(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (gate, arrivals) = Gate::new();
    let port = hung_icons(gate.clone());
    let private = PrivatePool::new(2);
    let jobs = LauncherJobs::with_pools(port.clone(), BlockingPool::Core, private.blocking());
    let first = cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx));
    let second = cx.update(|cx| jobs.icon(&gid("g2"), request(2), 36, cx));
    arrivals.wait(2);
    let third = cx.update(|cx| jobs.icon(&gid("g3"), request(3), 36, cx));

    drop(third);
    // A dropped GPUI task releases its future when the executor next
    // runs, and that is what cancels the pool job.
    cx.run_until_parked();
    gate.open();
    first.await;
    second.await;
    private.wait_idle();

    assert_eq!(port.icon_reads(), 2);
}

#[gpui::test]
async fn a_full_image_pool_answers_with_no_icon_at_once(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (hold, _held) = Gate::new();
    let (gate, _arrivals) = Gate::new();
    let port = hung_icons(gate);
    let private = PrivatePool::new(2);
    let held = fill(private, &hold);
    let jobs = LauncherJobs::with_pools(port.clone(), BlockingPool::Core, private.blocking());

    let image = cx
        .update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx))
        .await;

    hold.open();
    for job in held {
        job.await.expect("the held job ends");
    }
    assert!(matches!(image, IconLoad::Unavailable));
    assert_eq!(port.icon_reads(), 0);
}

#[gpui::test]
async fn an_icon_that_started_a_moment_before_the_deadline_is_asked_for_again(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (gate, arrivals) = Gate::new();
    let port = hung_icons(gate.clone());
    // A pool that needs an hour of running to call a job hanging.
    let private = PrivatePool::with_start_grace(2, Duration::from_secs(3600));
    let jobs = LauncherJobs::with_pools(port, BlockingPool::Core, private.blocking())
        .with_icon_deadline(Duration::from_secs(3600));
    let slow = cx.update(|cx| jobs.icon(&gid("g1"), request(1), 36, cx));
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

/// A port whose icons below `hang/` wait at `hang` and whose other icons
/// pass `quick`, which the test opens, and answer at once. Beside it the count
/// of the reads that went to `hang`.
fn some_hung(hang: Arc<Gate>, quick: Arc<Gate>) -> (Arc<FakeLauncher>, Arc<AtomicUsize>) {
    let hung_reads = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hung_reads);
    let port = FakeLauncher::default().reading_icons(move |icon| {
        let EntryIcon::GadgetFile { path, .. } = icon else {
            return None;
        };
        if path.as_str().starts_with("hang/") {
            counter.fetch_add(1, Ordering::SeqCst);
            hang.pass();
            return None;
        }
        quick.pass();
        Some(IconBytes {
            format: crate::ports::launcher::IconFormat::Png,
            bytes: png(16),
        })
    });
    (Arc::new(port), hung_reads)
}

/// The pool's only turn is held by gadget A's hung decode and gadget
/// B's icon waits for it. A's deadline passes first: A's waiter has
/// the pool judge its jobs, A's decode has run past `HUNG_THRESHOLD`, so B
/// gets the turn, and A's next icon decodes in A's other place.
#[gpui::test]
async fn a_hung_icon_decode_of_one_gadget_does_not_delay_anothers_or_its_next_icon(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (hang, hung_arrivals) = Gate::new();
    let (quick, quick_arrivals) = Gate::new();
    quick.open();
    let (port, hung_reads) = some_hung(hang.clone(), quick);
    let (private, clock) = PrivatePool::on_manual_clock(1);
    let jobs = |deadline: u64| {
        LauncherJobs::with_pools(port.clone(), BlockingPool::Core, private.blocking())
            .with_icon_deadline(Duration::from_secs(deadline))
    };
    let (jobs_a, jobs_b) = (jobs(10), jobs(3600));
    let hung = cx.update(|cx| jobs_a.icon(&gid("gadget-a"), icon("hang/1.png"), 36, cx));
    hung_arrivals.wait(1);
    let other = cx.update(|cx| jobs_b.icon(&gid("gadget-b"), icon("b.png"), 36, cx));

    clock.advance(HUNG_THRESHOLD + Duration::from_secs(1));
    cx.executor().advance_clock(Duration::from_secs(11));

    assert!(matches!(hung.await, IconLoad::Failed));
    // B never getting the turn fails here, before A's gate would let
    // A end by itself.
    quick_arrivals.wait_within(1, HANDOVER_TIMEOUT);
    assert!(matches!(other.await, IconLoad::Ready(_)));
    let again = cx
        .update(|cx| jobs_a.icon(&gid("gadget-a"), icon("a.png"), 36, cx))
        .await;
    assert!(
        matches!(again, IconLoad::Ready(_)),
        "gadget A's other place did not take its next icon"
    );
    assert_eq!(hung_reads.load(Ordering::SeqCst), 1);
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
    let (port, _hung_reads) = some_hung(hang.clone(), quick);
    let (private, clock) = PrivatePool::on_manual_clock(1);
    let jobs = |deadline: u64| {
        LauncherJobs::with_pools(port.clone(), BlockingPool::Core, private.blocking())
            .with_icon_deadline(Duration::from_secs(deadline))
    };
    let (jobs_long, jobs_short) = (jobs(3600), jobs(10));
    let hung = cx.update(|cx| jobs_long.icon(&gid("gadget-a"), icon("hang/1.png"), 36, cx));
    hung_arrivals.wait(1);
    let (next, next_arrivals) = Gate::new();
    next.open();
    let queued = private
        .pool()
        .spawn_for(DecodeSource::Website("c.example".to_owned()), move || {
            next.pass();
        })
        .expect("the pool has room");
    let waiting = cx.update(|cx| jobs_short.icon(&gid("gadget-b"), icon("b.png"), 36, cx));

    clock.advance(HUNG_THRESHOLD + Duration::from_secs(1));
    cx.executor().advance_clock(Duration::from_secs(11));

    assert!(matches!(waiting.await, IconLoad::Unavailable));
    next_arrivals.wait_within(1, HANDOVER_TIMEOUT);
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
    let width = torchsnap_ui::image::MAX_BOX_PNG_SIDE + 1;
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
    let task = cx.update(|cx| {
        jobs.content_image(
            &gid("notes"),
            crate::ports::launcher::Picture::Held(bytes),
            (8, 8),
            Fit::Contain,
            cx,
        )
    });

    let records = crate::test_support::log_capture::logged_during(|| cx.run_until_parked());

    assert!(matches!(task.await, ContentLoad::Failed));
    let warnings: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .collect();
    assert_eq!(warnings.len(), 1, "{records:?}");
    assert_eq!(warnings[0].field("gadget"), "notes");
    let message = &warnings[0].message;
    assert!(
        message.contains("Could not decode a picture of the gadget"),
        "{message}"
    );
    assert!(message.contains("a background task failed"), "{message}");
}
