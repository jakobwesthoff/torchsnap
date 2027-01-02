// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::test_support::ids::gid;
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use torchsnap_base::blob::{Blob, BlobError, ReadBounds};
use torchsnap_platform::fake::Fake;
use torchsnap_ui::image::Fit;
use torchsnap_ui_kit::primitives::ImageSource;

use super::*;
use crate::test_support::gate::FullImagePool;
use crate::test_support::mock_launcher::MockLauncher;
use crate::test_support::pools::{Counting, counted_executor_jobs};

/// A PNG of `side` by `side` clear pixels.
fn png(side: u32) -> Arc<[u8]> {
    shaded_png(side, 0)
}

/// A PNG of `side` by `side` pixels of the red `shade`: pictures of one
/// size whose bytes differ by their shade.
fn shaded_png(side: u32, shade: u8) -> Arc<[u8]> {
    let mut bytes = Vec::new();
    let pixel = image::Rgba([shade, 0, 0, if shade == 0 { 0 } else { 255 }]);
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(side, side, pixel))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes.into()
}

fn port() -> Arc<MockLauncher> {
    Arc::new(MockLauncher::new(Fake::new().platform()))
}

/// Jobs that decode on the test's executor, whose order the test runs.
fn jobs() -> LauncherJobs {
    LauncherJobs::new(port()).on_test_executor()
}

/// [`jobs`] with a count of the decodes asked of the pool.
fn counted_jobs() -> (LauncherJobs, &'static Counting) {
    counted_executor_jobs(port())
}

/// The picture under `key` in a box of 8 by 6 pixels.
fn request(key: &str) -> ImageRequest {
    ImageRequest {
        source: ImageSource::Key(key.to_owned()),
        box_px: (8, 6),
        fit: Fit::Contain,
    }
}

fn images(pictures: &[(&str, &Arc<[u8]>)]) -> ViewImages {
    Arc::new(
        pictures
            .iter()
            .map(|(key, bytes)| {
                (
                    ImageSource::Key((*key).to_owned()),
                    Picture::Held(Arc::clone(bytes)),
                )
            })
            .collect(),
    )
}

fn mount(
    cx: &mut TestAppContext,
    content: ContentImages,
) -> (Entity<ContentImages>, &mut VisualTestContext) {
    let cx = cx.add_empty_window();
    let entity = cx.update(|_, cx| cx.new(|_| content));
    (entity, cx)
}

/// A frame of `owner`'s view drew `requests`.
fn frame(
    entity: &Entity<ContentImages>,
    owner: &str,
    held: &ViewImages,
    requests: &[ImageRequest],
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| {
        entity.update(cx, |images, cx| {
            images.want(&gid(owner), held, requests.to_vec(), window, cx);
        });
    });
    cx.run_until_parked();
}

fn shown(
    entity: &Entity<ContentImages>,
    owner: &str,
    held: &ViewImages,
    request: &ImageRequest,
    cx: &mut VisualTestContext,
) -> Option<&'static str> {
    cx.read_entity(entity, |images, _| {
        images
            .shown(&gid(owner), held)
            .get(request)
            .map(|shown| match shown {
                ShownImage::Ready(_) => "ready",
                ShownImage::Failed => "failed",
            })
    })
}

/// Runs the test's tasks until no decode of `entity` is on its way.
/// A decode on a pool thread wakes its task from that thread, which
/// can come after the pool counts the job done. Panics after thirty
/// seconds.
fn settle_decodes(entity: &Entity<ContentImages>, cx: &mut VisualTestContext) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        let on_their_way = cx.read_entity(entity, |images, _| {
            images.decoding.len()
                + usize::from(images.waiting.is_some() && !images.refused.is_empty())
        });
        if on_their_way == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{on_their_way} decodes never ended"
        );
        std::thread::yield_now();
    }
}

#[gpui::test]
fn a_picture_the_view_holds_decodes_and_shows_once_ready(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let photo = png(8);
    let held = images(&[("photo", &photo)]);
    frame(&entity, "notes", &held, &[request("photo")], cx);
    assert_eq!(
        shown(&entity, "notes", &held, &request("photo"), cx),
        Some("ready")
    );
}

#[gpui::test]
fn a_picture_of_a_view_that_holds_no_bytes_at_all_shows_as_failed(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let none = images(&[]);
    frame(&entity, "notes", &none, &[request("gone")], cx);
    assert_eq!(
        shown(&entity, "notes", &none, &request("gone"), cx),
        Some("failed"),
        "it never comes, so it does not wait"
    );
    assert_eq!(
        shown(&entity, "other", &none, &request("gone"), cx),
        None,
        "another view's frame did not draw it"
    );
}

#[gpui::test]
fn the_same_bytes_in_a_later_update_decode_once(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let photo = png(8);
    frame(
        &entity,
        "notes",
        &images(&[("photo", &photo)]),
        &[request("photo")],
        cx,
    );
    // The next update's map is a new one that holds the same bytes.
    let later = images(&[("photo", &photo)]);
    frame(&entity, "notes", &later, &[request("photo")], cx);
    assert_eq!(decodes.dispatched(), 1);
    assert_eq!(
        shown(&entity, "notes", &later, &request("photo"), cx),
        Some("ready")
    );
}

/// A gadget hands the host the bytes it made for each answer, and
/// the host hands them on, so an unchanged picture can come in a new
/// buffer.
#[gpui::test]
fn the_same_bytes_in_another_buffer_show_at_once_and_decode_once(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let photo = png(8);
    frame(
        &entity,
        "notes",
        &images(&[("photo", &photo)]),
        &[request("photo")],
        cx,
    );
    settle_decodes(&entity, cx);
    let copy: Arc<[u8]> = Arc::from(&photo[..]);
    assert!(!Arc::ptr_eq(&photo, &copy));
    let later = images(&[("photo", &copy)]);
    let held = cx.read_entity(&entity, |images, _| {
        images.holds(&gid("notes"), &later, &request("photo"))
    });
    assert!(held, "the first frame of the update finds the picture");

    frame(&entity, "notes", &later, &[request("photo")], cx);
    assert_eq!(decodes.dispatched(), 1);
    assert_eq!(
        shown(&entity, "notes", &later, &request("photo"), cx),
        Some("ready")
    );
}

#[gpui::test]
fn equal_bytes_under_two_keys_decode_once(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let (photo, copy) = (png(8), png(8));
    let held = images(&[("photo", &photo), ("copy", &copy)]);
    frame(
        &entity,
        "notes",
        &held,
        &[request("photo"), request("copy")],
        cx,
    );
    settle_decodes(&entity, cx);
    assert_eq!(decodes.dispatched(), 1);
    assert_eq!(
        shown(&entity, "notes", &held, &request("copy"), cx),
        Some("ready")
    );
}

#[gpui::test]
fn bytes_that_are_no_picture_fail_once_with_a_warning(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let junk: Arc<[u8]> = Arc::from(&b"no picture"[..]);
    let held = images(&[("junk", &junk)]);
    let records = crate::test_support::log_capture::logged_during(|| {
        frame(&entity, "notes", &held, &[request("junk")], cx);
        frame(&entity, "notes", &held, &[request("junk")], cx);
    });
    assert_eq!(
        shown(&entity, "notes", &held, &request("junk"), cx),
        Some("failed")
    );
    assert_eq!(decodes.dispatched(), 1);
    let warned: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Warn)
        .collect();
    let gadgets: Vec<&str> = warned.iter().map(|record| record.field("gadget")).collect();
    assert_eq!(gadgets, ["notes"]);
    let warnings: Vec<&str> = warned
        .iter()
        .map(|record| record.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        [
            "Could not draw a picture of the gadget: the bytes are no PNG, WebP, ICO, JPEG, GIF or SVG picture"
        ]
    );
}

#[gpui::test]
fn one_gadget_filling_its_pictures_bytes_keeps_another_gadgets(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    // An 8 by 8 picture fits the 8 by 6 box as 6 by 6, 144 bytes: one
    // per gadget fits 200 bytes.
    let content = ContentImages::with_limits(jobs, 200, MAX_GADGET_PIXELS_PER_SECOND);
    let (entity, cx) = mount(cx, content);
    let (first, second, other) = (shaded_png(8, 1), shaded_png(8, 2), shaded_png(8, 3));
    let notes = images(&[("first", &first), ("second", &second)]);
    let photos = images(&[("other", &other)]);
    frame(&entity, "photos", &photos, &[request("other")], cx);
    frame(&entity, "notes", &notes, &[request("first")], cx);
    frame(&entity, "notes", &notes, &[request("second")], cx);

    frame(&entity, "photos", &photos, &[request("other")], cx);
    assert_eq!(decodes.dispatched(), 3, "the other gadget's picture stayed");
    frame(&entity, "notes", &notes, &[request("first")], cx);
    assert_eq!(
        decodes.dispatched(),
        4,
        "the first picture of notes was evicted"
    );
}

#[gpui::test]
fn a_decode_past_the_seconds_pixels_waits_for_the_next_second(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    // Each box is 48 pixels; a second holds one decode.
    let content = ContentImages::with_limits(jobs, MAX_GADGET_CACHE_BYTES, 48);
    let (entity, cx) = mount(cx, content);
    let (first, second) = (shaded_png(8, 1), shaded_png(8, 2));
    let held = images(&[("first", &first), ("second", &second)]);
    let both = [request("first"), request("second")];
    frame(&entity, "notes", &held, &both, cx);
    assert_eq!(decodes.dispatched(), 1);

    cx.executor().advance_clock(Duration::from_millis(999));
    frame(&entity, "notes", &held, &both, cx);
    assert_eq!(decodes.dispatched(), 1, "the second is not over");

    cx.executor().advance_clock(Duration::from_millis(1));
    frame(&entity, "notes", &held, &both, cx);
    assert_eq!(decodes.dispatched(), 2);
    assert_eq!(
        shown(&entity, "notes", &held, &request("second"), cx),
        Some("ready")
    );
}

#[gpui::test]
async fn a_refused_picture_is_asked_for_again_once_a_place_frees(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // A pool of the test's own whose every place a held job takes, so
    // it refuses the picture.
    let full = FullImagePool::new();
    let (jobs, decodes) = full.counted_jobs(port());
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let photo = png(8);
    let held = images(&[("photo", &photo)]);
    frame(&entity, "notes", &held, &[request("photo")], cx);
    assert_eq!(decodes.dispatched(), 1);
    frame(&entity, "notes", &held, &[request("photo")], cx);
    assert_eq!(
        decodes.dispatched(),
        1,
        "a refused picture waits for a place"
    );

    full.release().await;
    settle_decodes(&entity, cx);
    frame(&entity, "notes", &held, &[request("photo")], cx);
    assert_eq!(decodes.dispatched(), 2, "a freed place asks it again");
    settle_decodes(&entity, cx);
    assert_eq!(
        shown(&entity, "notes", &held, &request("photo"), cx),
        Some("ready")
    );
}

#[gpui::test]
fn a_request_for_bytes_the_view_lacks_fails_without_a_decode_and_the_frames_others_decode(
    cx: &mut TestAppContext,
) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let photo = png(8);
    let held = images(&[("photo", &photo)]);
    frame(
        &entity,
        "notes",
        &held,
        &[request("absent"), request("photo")],
        cx,
    );
    assert_eq!(decodes.dispatched(), 1, "only the held picture decodes");
    assert_eq!(
        shown(&entity, "notes", &held, &request("absent"), cx),
        Some("failed")
    );
    assert_eq!(
        shown(&entity, "notes", &held, &request("photo"), cx),
        Some("ready")
    );
}

#[gpui::test]
async fn a_picture_still_decoding_is_not_shown(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let full = FullImagePool::new();
    let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
    let photo = png(8);
    let held = images(&[("photo", &photo)]);

    frame(&entity, "notes", &held, &[request("photo")], cx);

    assert_eq!(
        shown(&entity, "notes", &held, &request("photo"), cx),
        None,
        "a picture that is loading draws nothing yet"
    );
    full.release().await;
    settle_decodes(&entity, cx);
}

#[gpui::test]
async fn two_refused_pictures_wait_for_one_place_and_both_ask_again(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let full = FullImagePool::new();
    let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
    let (first, second) = (shaded_png(8, 1), shaded_png(8, 2));
    let held = images(&[("first", &first), ("second", &second)]);
    let both = [request("first"), request("second")];

    frame(&entity, "notes", &held, &both, cx);
    let (refused, waiting) = cx.read_entity(&entity, |images, _| {
        (images.refused.len(), images.waiting.is_some())
    });
    assert_eq!(refused, 2, "the pool refused both");
    assert!(waiting, "one wait covers both");

    full.release().await;
    settle_decodes(&entity, cx);
    frame(&entity, "notes", &held, &both, cx);
    settle_decodes(&entity, cx);
    for key in ["first", "second"] {
        assert_eq!(
            shown(&entity, "notes", &held, &request(key), cx),
            Some("ready"),
            "{key}"
        );
    }
}

#[gpui::test]
async fn a_pool_that_tells_of_no_freed_place_leaves_a_refused_picture_for_the_next_tree(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let full = FullImagePool::new();
    let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
    cx.update(|_, cx| entity.update(cx, |images, _| images.freed = None));
    let photo = png(8);
    let held = images(&[("photo", &photo)]);

    frame(&entity, "notes", &held, &[request("photo")], cx);

    let (refused, waiting) = cx.read_entity(&entity, |images, _| {
        (images.refused.len(), images.waiting.is_some())
    });
    assert_eq!(refused, 1);
    assert!(!waiting, "nothing tells when a place frees");
    full.release().await;
}

#[gpui::test]
fn pictures_whose_bytes_the_view_no_longer_holds_leave_the_cache(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let (old, new) = (png(4), png(5));
    let before = images(&[("old", &old)]);
    frame(&entity, "g", &before, &[request("old")], cx);
    settle_decodes(&entity, cx);
    let held = |cx: &mut VisualTestContext| {
        cx.read_entity(&entity, |images, _| {
            images.caches.get("g").map_or(0, |cache| cache.len())
        })
    };
    assert_eq!(held(cx), 1);

    let after = images(&[("new", &new)]);
    frame(&entity, "g", &after, &[request("new")], cx);
    settle_decodes(&entity, cx);

    assert_eq!(held(cx), 1, "the old picture stayed");
}

/// The decoded picture of `request`, when the launcher holds it.
fn drawn_picture(
    entity: &Entity<ContentImages>,
    held: &ViewImages,
    request: &ImageRequest,
    cx: &mut VisualTestContext,
) -> Option<Arc<gpui::RenderImage>> {
    cx.read_entity(entity, |images, _| {
        match images.shown(&gid("g"), held).get(request) {
            Some(ShownImage::Ready(picture)) => Some(Arc::clone(picture)),
            _ => None,
        }
    })
}

/// The pixels of the first frame of `picture`.
fn pixels_of(picture: &gpui::RenderImage) -> Vec<u8> {
    picture
        .as_bytes(0)
        .expect("a decoded picture has a first frame")
        .to_vec()
}

#[gpui::test]
fn other_bytes_under_the_same_key_draw_the_new_picture_and_drop_the_old_decode(
    cx: &mut TestAppContext,
) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let (old, new) = (shaded_png(8, 0), shaded_png(8, 200));
    let before = images(&[("p", &old)]);
    frame(&entity, "g", &before, &[request("p")], cx);
    settle_decodes(&entity, cx);
    let old_pixels = pixels_of(&drawn_picture(&entity, &before, &request("p"), cx).expect("ready"));

    // The session now holds the new bytes under the same key: the old
    // decode answers for no frame, before the new one is made.
    let after = images(&[("p", &new)]);
    assert!(
        drawn_picture(&entity, &after, &request("p"), cx).is_none(),
        "the old decode is not the picture of the new bytes"
    );
    frame(&entity, "g", &after, &[request("p")], cx);
    settle_decodes(&entity, cx);

    let drawn = drawn_picture(&entity, &after, &request("p"), cx).expect("ready");
    assert_ne!(pixels_of(&drawn), old_pixels, "the new bytes are drawn");
    assert_eq!(decodes.dispatched(), 2);
    let held = cx.read_entity(&entity, |images, _| {
        images.caches.get("g").map_or(0, |cache| cache.len())
    });
    assert_eq!(held, 1, "the decode of the old bytes is gone");
}

#[gpui::test]
fn the_source_bytes_count_toward_a_gadgets_budget(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let picture = png(4);
    let held = images(&[("p", &picture)]);
    frame(&entity, "g", &held, &[request("p")], cx);
    settle_decodes(&entity, cx);
    let bytes = cx.read_entity(&entity, |images, _| {
        images.caches.get("g").map_or(0, |cache| cache.held_bytes())
    });
    assert!(
        bytes >= picture.len() as u64,
        "the cache counts {bytes} bytes for a {}-byte source",
        picture.len()
    );
}

// =========================================================
// Stored blobs
// =========================================================

/// A stored blob of a small PNG that counts its reads and answers each with
/// `failure` once there is one.
struct FakeStored {
    picture: Arc<[u8]>,
    /// The length it says it has.
    size: u64,
    /// How many bytes one read gives at most.
    piece: usize,
    reads: AtomicUsize,
    failure: Mutex<Option<fn() -> BlobError>>,
    /// The deadline of each read.
    deadlines: Mutex<Vec<Instant>>,
}

impl FakeStored {
    fn new() -> Arc<Self> {
        Self::in_pieces(usize::MAX, 0)
    }

    /// A blob whose reads give at most `piece` bytes each, and which says it
    /// has `missing` bytes more than it gives.
    fn in_pieces(piece: usize, missing: u64) -> Arc<Self> {
        let picture = png(8);
        Arc::new(Self {
            size: picture.len() as u64 + missing,
            picture,
            piece,
            reads: AtomicUsize::new(0),
            failure: Mutex::new(None),
            deadlines: Mutex::new(Vec::new()),
        })
    }

    fn fail_with(&self, failure: Option<fn() -> BlobError>) {
        *self.failure.lock().expect("not poisoned") = failure;
    }
}

impl Blob for FakeStored {
    fn size_bytes(&self) -> u64 {
        self.size
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(
        &self,
        offset: u64,
        max_bytes: usize,
        bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        self.deadlines
            .lock()
            .expect("not poisoned")
            .push(bounds.deadline);
        self.reads.fetch_add(1, Ordering::SeqCst);
        if let Some(failure) = *self.failure.lock().expect("not poisoned") {
            return Err(failure());
        }
        let rest = &self.picture[offset as usize..];
        Ok(rest[..rest.len().min(max_bytes).min(self.piece)].to_vec())
    }
}

/// What a session that shows `blob` under the key `stored` holds. Each call
/// makes a new set, as each update of a session does.
fn showing(blob: &Arc<FakeStored>) -> ViewImages {
    let blob: Arc<dyn Blob> = blob.clone();
    Arc::new(HashMap::from([(
        ImageSource::Blob("stored".to_owned()),
        Picture::Stored(blob),
    )]))
}

fn stored_request() -> ImageRequest {
    ImageRequest {
        source: ImageSource::Blob("stored".to_owned()),
        box_px: (8, 6),
        fit: Fit::Contain,
    }
}

#[gpui::test]
fn an_unchanged_stored_picture_is_read_once_over_changing_trees(cx: &mut TestAppContext) {
    let (jobs, decodes) = counted_jobs();
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let blob = FakeStored::new();

    for _ in 0..3 {
        frame(&entity, "g", &showing(&blob), &[stored_request()], cx);
        settle_decodes(&entity, cx);
    }

    assert_eq!(decodes.dispatched(), 1);
    assert_eq!(blob.reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        shown(&entity, "g", &showing(&blob), &stored_request(), cx),
        Some("ready")
    );
}

#[gpui::test]
fn a_blob_deleted_after_it_was_drawn_stays_and_one_deleted_before_fails(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let drawn = FakeStored::new();
    frame(&entity, "g", &showing(&drawn), &[stored_request()], cx);
    settle_decodes(&entity, cx);
    drawn.fail_with(Some(|| BlobError::Gone));

    frame(&entity, "g", &showing(&drawn), &[stored_request()], cx);

    assert_eq!(
        shown(&entity, "g", &showing(&drawn), &stored_request(), cx),
        Some("ready")
    );
    let deleted = FakeStored::new();
    deleted.fail_with(Some(|| BlobError::Gone));
    let records = crate::test_support::log_capture::logged_during(|| {
        frame(&entity, "g", &showing(&deleted), &[stored_request()], cx);
        settle_decodes(&entity, cx);
    });
    assert!(
        !records
            .iter()
            .any(|record| record.level <= log::Level::Warn),
        "{records:?}"
    );
    assert_eq!(
        shown(&entity, "g", &showing(&deleted), &stored_request(), cx),
        Some("failed")
    );
}

#[gpui::test]
fn a_blob_not_read_in_time_is_asked_again_and_then_drawn(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let blob = FakeStored::new();
    blob.fail_with(Some(|| BlobError::Stopped));
    let held = showing(&blob);
    frame(&entity, "g", &held, &[stored_request()], cx);
    settle_decodes(&entity, cx);
    assert_eq!(shown(&entity, "g", &held, &stored_request(), cx), None);
    blob.fail_with(None);

    cx.update(|_, cx| entity.update(cx, |images, cx| images.ask_refused_again(cx)));
    frame(&entity, "g", &held, &[stored_request()], cx);
    settle_decodes(&entity, cx);

    assert_eq!(
        shown(&entity, "g", &held, &stored_request(), cx),
        Some("ready")
    );
}

#[gpui::test]
fn a_picture_read_in_pieces_is_drawn_and_one_that_ends_too_early_fails(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let whole = FakeStored::in_pieces(16, 0);
    frame(&entity, "g", &showing(&whole), &[stored_request()], cx);
    settle_decodes(&entity, cx);
    assert_eq!(
        shown(&entity, "g", &showing(&whole), &stored_request(), cx),
        Some("ready")
    );

    let short = FakeStored::in_pieces(16, 1);
    frame(&entity, "g", &showing(&short), &[stored_request()], cx);
    settle_decodes(&entity, cx);
    assert_eq!(
        shown(&entity, "g", &showing(&short), &stored_request(), cx),
        Some("failed")
    );
}

#[gpui::test]
fn a_stored_picture_is_read_with_a_deadline_of_five_seconds(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let blob = FakeStored::new();

    let before = Instant::now();
    frame(&entity, "g", &showing(&blob), &[stored_request()], cx);
    settle_decodes(&entity, cx);
    let after = Instant::now();

    let deadlines = blob.deadlines.lock().expect("not poisoned");
    let limit = Duration::from_secs(5);
    assert!(deadlines[0] >= before + limit && deadlines[0] <= after + limit);
}

#[gpui::test]
async fn a_queued_picture_that_leaves_the_session_is_never_read(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    // Both threads hold a job, so the picture's decode waits in the queue.
    let full = FullImagePool::holding(2);
    let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
    let blob = FakeStored::new();
    frame(&entity, "g", &showing(&blob), &[stored_request()], cx);

    frame(&entity, "g", &ViewImages::default(), &[], cx);
    // A cancelled job drops what it captured before any thread is free.
    assert_eq!(Arc::strong_count(&blob), 1);
    full.release().await;
    settle_decodes(&entity, cx);

    assert_eq!(blob.reads.load(Ordering::SeqCst), 0);
}

#[gpui::test]
async fn a_queued_picture_stays_when_another_gadget_draws(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let full = FullImagePool::holding(2);
    let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
    let blob = FakeStored::new();
    frame(&entity, "a", &showing(&blob), &[stored_request()], cx);

    frame(&entity, "b", &ViewImages::default(), &[], cx);
    full.release().await;
    settle_decodes(&entity, cx);

    assert_eq!(blob.reads.load(Ordering::SeqCst), 1);
}

#[gpui::test]
async fn a_refused_picture_stays_refused_when_another_gadget_draws(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let full = FullImagePool::new();
    let (jobs, decodes) = full.counted_jobs(port());
    let (entity, cx) = mount(cx, ContentImages::new(jobs));
    let blob = FakeStored::new();
    let held = showing(&blob);
    frame(&entity, "a", &held, &[stored_request()], cx);

    frame(&entity, "b", &ViewImages::default(), &[], cx);
    frame(&entity, "a", &held, &[stored_request()], cx);

    assert_eq!(decodes.dispatched(), 1);
    full.release().await;
}

#[gpui::test]
fn a_stored_picture_that_left_the_screen_lets_its_handle_go(cx: &mut TestAppContext) {
    let (entity, cx) = mount(cx, ContentImages::new(jobs()));
    let blob = FakeStored::new();
    let handle = Arc::downgrade(&blob);
    let held = showing(&blob);
    drop(blob);
    frame(&entity, "g", &held, &[stored_request()], cx);
    settle_decodes(&entity, cx);
    let release = |on_screen: &[&ViewImages], cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            entity.update(cx, |images, cx| {
                images.release_stored(on_screen, window, cx)
            });
        });
    };

    release(&[&held], cx);
    assert_eq!(
        shown(&entity, "g", &held, &stored_request(), cx),
        Some("ready"),
        "what a view still shows stays"
    );
    release(&[], cx);
    drop(held);

    assert!(handle.upgrade().is_none(), "the launcher holds the blob");
}
