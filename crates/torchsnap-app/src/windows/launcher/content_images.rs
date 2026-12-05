// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pictures of a gadget's view, decoded for the launcher's frames.
//!
//! Each frame of a view tells which pictures it drew and the box each
//! one takes ([`ImageRequest`]). A picture whose decode for that box the
//! launcher holds is drawn; any other is decoded on the image pool in
//! the share of the gadget that sent it, and draws once it is ready.
//!
//! Three bounds keep one gadget from taking what the others need: the
//! decoded pictures of one gadget, with the source bytes their keys hold,
//! take at most [`GADGET_CACHE_BYTES`], the least recently drawn going
//! first, and pictures whose bytes the session no longer holds leave; a gadget's decodes yield at most
//! [`GADGET_PIXELS_PER_SECOND`] decoded pixels in a second, and a decode
//! past that waits for the next second; and the image pool runs at most
//! two of a gadget's decodes at once and refuses more than it queues.
//!
//! A picture the pool refused is asked for again once a place of the pool
//! frees, or when the view sends its next tree; nothing waits on a timer.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Task, Window};
use torchsnap_ui::image::{ImageCache, ImageKey, ImageState};

use crate::models::launcher_jobs::{ContentLoad, LauncherJobs};
use crate::ports::launcher::ViewImages;
use crate::shared::gadget_view::{ImageRequest, ShownImage};

/// The most decoded picture bytes the launcher keeps for one gadget.
pub(super) const GADGET_CACHE_BYTES: u64 = 64 * 1024 * 1024;

/// The most pixels the decodes of one gadget yield in a second.
pub(super) const GADGET_PIXELS_PER_SECOND: u64 = 32_000_000;

/// A picture's bytes, the same picture for as long as the session holds
/// them: the host hands the same bytes on with every update, so the
/// pointer names them, and the key holds them, so no other picture can
/// take their place in memory while the key lives.
#[derive(Clone)]
struct Bytes(Arc<[u8]>);

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Bytes {}

impl Hash for Bytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.0) as *const u8 as usize).hash(state);
        self.0.len().hash(state);
    }
}

/// One decode of a picture: its bytes fitted into a box.
#[derive(Clone, PartialEq, Eq, Hash)]
struct ContentKey {
    bytes: Bytes,
    box_px: (u32, u32),
    fit: torchsnap_ui::image::Fit,
}

impl ContentKey {
    fn of(request: &ImageRequest, images: &ViewImages) -> Option<Self> {
        let bytes = images.get(&request.source)?;
        Some(Self {
            bytes: Bytes(Arc::clone(bytes)),
            box_px: request.box_px,
            fit: request.fit,
        })
    }

    /// The cache's key. The box is part of the content key, so the pixel
    /// size of the icon caches has no use here.
    fn cached(&self) -> ImageKey<ContentKey> {
        ImageKey::new(self.clone(), 0)
    }

    fn pixels(&self) -> u64 {
        u64::from(self.box_px.0) * u64::from(self.box_px.1)
    }
}

pub(super) struct ContentImages {
    jobs: LauncherJobs,
    cache_bytes: u64,
    pixels_per_second: u64,
    /// Per gadget, its decoded pictures.
    caches: HashMap<String, ImageCache<ContentKey>>,
    /// The decodes on their way, by gadget and picture.
    decoding: HashMap<(String, ContentKey), Task<()>>,
    /// The decodes the pool refused, asked for again once a place frees.
    refused: HashSet<(String, ContentKey)>,
    /// The pool's count of freed places, marked seen before each submit.
    freed: Option<tokio::sync::watch::Receiver<u64>>,
    /// Waits for a place to free while a decode is refused.
    waiting: Option<Task<()>>,
    /// Per gadget, the start of its current second and the pixels its
    /// decodes took in it.
    second: HashMap<String, (Instant, u64)>,
    /// Asks the frames again once a second whose pixels ran out is over.
    next_second: Option<Task<()>>,
    /// The pictures the last frame drew, with the gadget that drew them.
    drawn: (String, Vec<ImageRequest>),
    /// The pictures the session held when the caches were last pruned.
    pruned_for: Option<ViewImages>,
    /// How many decodes started, for tests.
    #[cfg(test)]
    started: usize,
}

impl ContentImages {
    pub(super) fn new(jobs: LauncherJobs) -> Self {
        Self::with_limits(jobs, GADGET_CACHE_BYTES, GADGET_PIXELS_PER_SECOND)
    }

    fn with_limits(jobs: LauncherJobs, cache_bytes: u64, pixels_per_second: u64) -> Self {
        let freed = jobs.places_freed();
        Self {
            jobs,
            cache_bytes,
            pixels_per_second,
            caches: HashMap::new(),
            decoding: HashMap::new(),
            refused: HashSet::new(),
            freed,
            waiting: None,
            second: HashMap::new(),
            next_second: None,
            drawn: (String::new(), Vec::new()),
            pruned_for: None,
            #[cfg(test)]
            started: 0,
        }
    }

    /// The decoded pictures of the last frame of `owner`'s view, by what
    /// the frame asked for.
    pub(super) fn shown(
        &self,
        owner: &str,
        images: &ViewImages,
    ) -> Arc<HashMap<ImageRequest, ShownImage>> {
        let (drawn_owner, requests) = &self.drawn;
        let Some(cache) = self.caches.get(owner).filter(|_| drawn_owner == owner) else {
            return Arc::default();
        };
        Arc::new(
            requests
                .iter()
                .filter_map(|request| {
                    let key = ContentKey::of(request, images)?;
                    let shown = match cache.peek(&key.cached())? {
                        ImageState::Ready(picture) => ShownImage::Ready(Arc::clone(picture)),
                        ImageState::Failed => ShownImage::Failed,
                        ImageState::Loading => return None,
                    };
                    Some((request.clone(), shown))
                })
                .collect(),
        )
    }

    /// A frame of `owner`'s view drew `requests`; the pictures it lacks are
    /// decoded, in the frame's order.
    pub(super) fn want(
        &mut self,
        owner: &str,
        images: &ViewImages,
        requests: Vec<ImageRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.prune(owner, images, window, cx);
        for request in &requests {
            let Some(key) = ContentKey::of(request, images) else {
                continue;
            };
            let cache = self.caches.entry(owner.to_owned()).or_insert_with(|| {
                // A key holds its source bytes, so they count too.
                ImageCache::with_budget_and_key_cost(self.cache_bytes, |key: &ContentKey| {
                    key.bytes.0.len() as u64
                })
            });
            let waiting = (owner.to_owned(), key.clone());
            // Marks the picture as drawn, which keeps it in the cache.
            match cache.get(&key.cached()) {
                Some(ImageState::Ready(_) | ImageState::Failed) => continue,
                // Loading with no decode on its way: the pool refused it,
                // and it is asked for again unless it still waits.
                Some(ImageState::Loading)
                    if self.decoding.contains_key(&waiting) || self.refused.contains(&waiting) =>
                {
                    continue;
                }
                Some(ImageState::Loading) | None => {}
            }
            if !self.take_pixels(owner, key.pixels(), now, cx) {
                continue;
            }
            self.decode(owner, key, window, cx);
        }
        self.drawn = (owner.to_owned(), requests);
    }

    /// Drops `owner`'s pictures whose bytes `images`, what the session
    /// holds now, no longer names, once per new set of images: their keys
    /// would keep the bytes alive.
    fn prune(
        &mut self,
        owner: &str,
        images: &ViewImages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .pruned_for
            .as_ref()
            .is_some_and(|pruned| Arc::ptr_eq(pruned, images))
        {
            return;
        }
        self.pruned_for = Some(Arc::clone(images));
        let held: HashSet<*const u8> = images
            .values()
            .map(|bytes| Arc::as_ptr(bytes) as *const u8)
            .collect();
        let holds = |key: &ContentKey| held.contains(&(Arc::as_ptr(&key.bytes.0) as *const u8));
        if let Some(cache) = self.caches.get_mut(owner) {
            cache.retain(holds, window, cx);
        }
        self.refused.retain(|(_, key)| holds(key));
    }

    /// The view sent a new tree: the pictures the pool refused are asked
    /// for again with its next frame.
    pub(super) fn ask_refused_again(&mut self, cx: &mut Context<Self>) {
        if !self.refused.is_empty() {
            self.refused.clear();
            cx.notify();
        }
    }

    /// Whether a decode of `pixels` fits `owner`'s current second. One that
    /// does not waits for the next, and the frames are asked again then.
    /// The first decode of a second always fits, so a picture larger than
    /// a second's pixels still decodes.
    fn take_pixels(
        &mut self,
        owner: &str,
        pixels: u64,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> bool {
        let (start, used) = self.second.entry(owner.to_owned()).or_insert((now, 0));
        if now.saturating_duration_since(*start) >= Duration::from_secs(1) {
            *start = now;
            *used = 0;
        }
        if *used > 0 && *used + pixels > self.pixels_per_second {
            if self.next_second.is_none() {
                let wait =
                    Duration::from_secs(1).saturating_sub(now.saturating_duration_since(*start));
                self.next_second = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                        this.next_second = None;
                        cx.notify();
                    }));
                }));
            }
            return false;
        }
        *used += pixels;
        true
    }

    fn decode(
        &mut self,
        owner: &str,
        key: ContentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(test)]
        {
            self.started += 1;
        }
        // A refused decode asked again is still marked loading.
        if let Some(cache) = self.caches.get_mut(owner)
            && cache.peek(&key.cached()).is_none()
        {
            cache.mark_loading(key.cached());
        }
        // A place that frees from now on wakes a refused decode.
        if let Some(freed) = &mut self.freed {
            freed.borrow_and_update();
        }
        let job = self
            .jobs
            .content_image(owner, Arc::clone(&key.bytes.0), key.box_px, key.fit, cx);
        let waiting = (owner.to_owned(), key.clone());
        let task = cx.spawn_in(window, {
            let waiting = waiting.clone();
            async move |this, cx| {
                let load = job.await;
                torchsnap_ui::released::ignore_released(this.update_in(cx, |this, window, cx| {
                    this.decoding.remove(&waiting);
                    let (owner, key) = waiting;
                    let picture = match load {
                        ContentLoad::Ready(picture) => Some(picture),
                        ContentLoad::Failed => None,
                        ContentLoad::Unavailable => {
                            this.refused.insert((owner, key));
                            this.wait_for_a_place(cx);
                            return;
                        }
                    };
                    if let Some(cache) = this.caches.get_mut(&owner) {
                        cache.finish(key.cached(), picture, window, cx);
                    }
                    cx.notify();
                }));
            }
        });
        self.decoding.insert(waiting, task);
    }

    /// Asks the refused decodes again once the pool frees a place. Without
    /// a pool that tells, they wait for the view's next tree.
    fn wait_for_a_place(&mut self, cx: &mut Context<Self>) {
        if self.waiting.is_some() {
            return;
        }
        let Some(mut freed) = self.freed.clone() else {
            return;
        };
        self.waiting = Some(cx.spawn(async move |this, cx| {
            // An error means the pool is gone; the next tree asks again.
            let freed_a_place = freed.changed().await.is_ok();
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| {
                this.waiting = None;
                if freed_a_place {
                    this.ask_refused_again(cx);
                }
            }));
        }));
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
    use torchsnap_gadget_ui::model::ImageSource;
    use torchsnap_platform::fake::Fake;
    use torchsnap_ui::image::Fit;

    use super::*;
    use crate::test_support::gate::FullImagePool;
    use crate::test_support::mock_launcher::MockLauncher;

    /// A PNG of `side` by `side` pixels.
    fn png(side: u32) -> Arc<[u8]> {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(side, side))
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
                .map(|(key, bytes)| (ImageSource::Key((*key).to_owned()), Arc::clone(bytes)))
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
                images.want(owner, held, requests.to_vec(), window, cx);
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
                .shown(owner, held)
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

    fn started(entity: &Entity<ContentImages>, cx: &mut VisualTestContext) -> usize {
        cx.read_entity(entity, |images, _| images.started)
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
    fn the_same_bytes_in_a_later_update_decode_once(cx: &mut TestAppContext) {
        let (entity, cx) = mount(cx, ContentImages::new(jobs()));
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
        assert_eq!(started(&entity, cx), 1);
        assert_eq!(
            shown(&entity, "notes", &later, &request("photo"), cx),
            Some("ready")
        );
    }

    #[gpui::test]
    fn bytes_that_are_no_picture_fail_once_with_a_warning(cx: &mut TestAppContext) {
        let (entity, cx) = mount(cx, ContentImages::new(jobs()));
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
        assert_eq!(started(&entity, cx), 1);
        let warnings: Vec<&str> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .map(|record| record.message.as_str())
            .collect();
        assert_eq!(
            warnings,
            [
                "a picture of the gadget notes is not drawn: the bytes are no PNG, WebP, ICO, JPEG, GIF or SVG picture"
            ]
        );
    }

    #[gpui::test]
    fn one_gadget_filling_its_pictures_bytes_keeps_another_gadgets(cx: &mut TestAppContext) {
        // An 8 by 8 picture fits the 8 by 6 box as 6 by 6, 144 bytes: one
        // per gadget fits 200 bytes.
        let content = ContentImages::with_limits(jobs(), 200, GADGET_PIXELS_PER_SECOND);
        let (entity, cx) = mount(cx, content);
        let (first, second, other) = (png(8), png(8), png(8));
        let notes = images(&[("first", &first), ("second", &second)]);
        let photos = images(&[("other", &other)]);
        frame(&entity, "photos", &photos, &[request("other")], cx);
        frame(&entity, "notes", &notes, &[request("first")], cx);
        frame(&entity, "notes", &notes, &[request("second")], cx);

        frame(&entity, "photos", &photos, &[request("other")], cx);
        assert_eq!(started(&entity, cx), 3, "the other gadget's picture stayed");
        frame(&entity, "notes", &notes, &[request("first")], cx);
        assert_eq!(
            started(&entity, cx),
            4,
            "the first picture of notes was evicted"
        );
    }

    #[gpui::test]
    fn a_decode_past_the_seconds_pixels_waits_for_the_next_second(cx: &mut TestAppContext) {
        // Each box is 48 pixels; a second holds one decode.
        let content = ContentImages::with_limits(jobs(), GADGET_CACHE_BYTES, 48);
        let (entity, cx) = mount(cx, content);
        let (first, second) = (png(8), png(8));
        let held = images(&[("first", &first), ("second", &second)]);
        let both = [request("first"), request("second")];
        frame(&entity, "notes", &held, &both, cx);
        assert_eq!(started(&entity, cx), 1);

        cx.executor().advance_clock(Duration::from_millis(999));
        frame(&entity, "notes", &held, &both, cx);
        assert_eq!(started(&entity, cx), 1, "the second is not over");

        cx.executor().advance_clock(Duration::from_millis(1));
        frame(&entity, "notes", &held, &both, cx);
        assert_eq!(started(&entity, cx), 2);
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
        let (entity, cx) = mount(cx, ContentImages::new(full.jobs(port())));
        let photo = png(8);
        let held = images(&[("photo", &photo)]);
        frame(&entity, "notes", &held, &[request("photo")], cx);
        assert_eq!(started(&entity, cx), 1);
        frame(&entity, "notes", &held, &[request("photo")], cx);
        assert_eq!(
            started(&entity, cx),
            1,
            "a refused picture waits for a place"
        );

        full.release().await;
        settle_decodes(&entity, cx);
        frame(&entity, "notes", &held, &[request("photo")], cx);
        assert_eq!(started(&entity, cx), 2, "a freed place asks it again");
        settle_decodes(&entity, cx);
        assert_eq!(
            shown(&entity, "notes", &held, &request("photo"), cx),
            Some("ready")
        );
    }

    #[gpui::test]
    fn a_request_for_bytes_the_view_lacks_is_skipped_and_the_frames_others_decode(
        cx: &mut TestAppContext,
    ) {
        let (entity, cx) = mount(cx, ContentImages::new(jobs()));
        let photo = png(8);
        let held = images(&[("photo", &photo)]);
        frame(
            &entity,
            "notes",
            &held,
            &[request("absent"), request("photo")],
            cx,
        );
        assert_eq!(started(&entity, cx), 1, "only the held picture decodes");
        assert_eq!(shown(&entity, "notes", &held, &request("absent"), cx), None);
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
        let (first, second) = (png(8), png(8));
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
}
