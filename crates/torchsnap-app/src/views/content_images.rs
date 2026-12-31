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
//! take at most [`MAX_GADGET_CACHE_BYTES`], the least recently drawn going
//! first, and pictures whose bytes the session no longer holds leave; a gadget's decodes yield at most
//! [`MAX_GADGET_PIXELS_PER_SECOND`] decoded pixels in a second, and a decode
//! past that waits for the next second; and the image pool runs at most
//! two of a gadget's decodes at once and refuses more than it queues.
//!
//! A picture the pool refused is asked for again once a place of the pool
//! frees, or when the view sends its next tree; nothing waits on a timer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui::{Context, SharedString, Task, Window};
use torchsnap_base::blob::Blob;
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_ui::image::{ImageCache, ImageKey, ImageState};

use crate::models::launcher_jobs::{ContentLoad, LauncherJobs};
use crate::ports::launcher::{Picture, ViewImages};
use crate::views::owner;

/// A picture of a view as the launcher decodes it: from the bytes of
/// `source`, fitted into a box of `box_px` device pixels as `fit` says.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageRequest {
    pub(crate) source: torchsnap_ui_kit::primitives::ImageSource,
    pub(crate) box_px: (u32, u32),
    pub(crate) fit: torchsnap_ui::image::Fit,
}

/// A decoded picture, or the end of trying: the image's box stays empty.
#[derive(Clone)]
pub(crate) enum ShownImage {
    Ready(Arc<gpui::RenderImage>),
    Failed,
}

/// The most decoded picture bytes the launcher keeps for one gadget.
pub(crate) const MAX_GADGET_CACHE_BYTES: u64 = 64 * 1024 * 1024;

/// The most pixels the decodes of one gadget yield in a second.
pub(crate) const MAX_GADGET_PIXELS_PER_SECOND: u64 = 32_000_000;

/// A blake3 digest of a picture's bytes.
type Digest = [u8; 32];

/// A picture's bytes, known by their content: the same picture in any
/// buffer. An unchanged picture of an inline view can come in a new
/// buffer with each answer: a native gadget's as the gadget made them, a
/// package file once the host's file cache dropped it. The buffer's
/// address does not name the picture. The key holds the bytes it was
/// made of, for the decode.
#[derive(Clone)]
struct Bytes {
    digest: Digest,
    bytes: Arc<[u8]>,
}

impl PartialEq for Bytes {
    fn eq(&self, other: &Self) -> bool {
        self.digest == other.digest
    }
}

impl Eq for Bytes {}

impl Hash for Bytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.digest.hash(state);
    }
}

/// The digest of each buffer of picture bytes met, by the buffer's
/// address, so a buffer is hashed once however many updates hand it on.
/// The weak handle keeps the allocation, so no other buffer can take the
/// address while its entry lives; an entry whose buffer is gone leaves at
/// the next prune.
#[derive(Default)]
struct Digests(RefCell<HashMap<usize, DigestOf>>);

/// A buffer met, and the digest of its bytes.
type DigestOf = (Weak<[u8]>, Digest);

impl Digests {
    fn of(&self, bytes: &Arc<[u8]>) -> Bytes {
        let address = Arc::as_ptr(bytes) as *const u8 as usize;
        let digest = self
            .0
            .borrow_mut()
            .entry(address)
            .or_insert_with(|| (Arc::downgrade(bytes), *blake3::hash(bytes).as_bytes()))
            .1;
        Bytes {
            digest,
            bytes: Arc::clone(bytes),
        }
    }

    fn prune(&self) {
        self.0
            .borrow_mut()
            .retain(|_, (bytes, _)| bytes.strong_count() > 0);
    }
}

/// A stored blob, known by its handle: reading it to know its content would
/// cost as much as drawing it, and the host hands on one handle while a key
/// is unchanged. A key that holds the handle keeps its address taken.
#[derive(Clone)]
struct Handle(Arc<dyn Blob>);

impl Handle {
    fn address(&self) -> usize {
        Arc::as_ptr(&self.0) as *const u8 as usize
    }
}

impl PartialEq for Handle {
    fn eq(&self, other: &Self) -> bool {
        self.address() == other.address()
    }
}

impl Eq for Handle {}

impl Hash for Handle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.address().hash(state);
    }
}

/// What a decode reads.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Source {
    Held(Bytes),
    Stored(Handle),
}

impl Source {
    fn of(picture: &Picture, digests: &Digests) -> Self {
        match picture {
            Picture::Held(bytes) => Self::Held(digests.of(bytes)),
            Picture::Stored(blob) => Self::Stored(Handle(Arc::clone(blob))),
        }
    }

    fn picture(&self) -> Picture {
        match self {
            Self::Held(held) => Picture::Held(Arc::clone(&held.bytes)),
            Self::Stored(handle) => Picture::Stored(Arc::clone(&handle.0)),
        }
    }

    /// The bytes a cache key of this source keeps alive.
    fn held_bytes(&self) -> u64 {
        match self {
            Self::Held(held) => held.bytes.len() as u64,
            Self::Stored(_) => 0,
        }
    }
}

/// One decode of a picture: its source fitted into a box.
#[derive(Clone, PartialEq, Eq, Hash)]
struct ContentKey {
    source: Source,
    box_px: (u32, u32),
    fit: torchsnap_ui::image::Fit,
}

impl ContentKey {
    fn of(request: &ImageRequest, images: &ViewImages, digests: &Digests) -> Option<Self> {
        let picture = images.get(&request.source)?;
        Some(Self {
            source: Source::of(picture, digests),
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

pub(crate) struct ContentImages {
    jobs: LauncherJobs,
    cache_bytes: u64,
    pixels_per_second: u64,
    /// Per gadget, its decoded pictures.
    caches: HashMap<GadgetId, ImageCache<ContentKey>>,
    /// The decodes on their way, by gadget and picture.
    decoding: HashMap<(GadgetId, ContentKey), Task<()>>,
    /// The decodes the pool refused, asked for again once a place frees.
    refused: HashSet<(GadgetId, ContentKey)>,
    /// The pool's count of freed places, marked seen before each submit.
    freed: Option<tokio::sync::watch::Receiver<u64>>,
    /// Waits for a place to free while a decode is refused.
    waiting: Option<Task<()>>,
    /// Per gadget, the start of its current second and the pixels its
    /// decodes took in it.
    second: HashMap<GadgetId, (Instant, u64)>,
    /// Asks the frames again once a second whose pixels ran out is over.
    next_second: Option<Task<()>>,
    /// The pictures the last frame drew, with the gadget that drew them.
    drawn: Option<(GadgetId, Vec<ImageRequest>)>,
    /// The pictures the session held when the caches were last pruned.
    pruned_for: Option<ViewImages>,
    digests: Digests,
}

impl ContentImages {
    pub(crate) fn new(jobs: LauncherJobs) -> Self {
        Self::with_limits(jobs, MAX_GADGET_CACHE_BYTES, MAX_GADGET_PIXELS_PER_SECOND)
    }

    /// Pictures with limits of their own, for the tests of the limits and
    /// the docs gallery, which lowers the pixel budget to show a picture
    /// that waits for its turn.
    pub(crate) fn with_limits(
        jobs: LauncherJobs,
        cache_bytes: u64,
        pixels_per_second: u64,
    ) -> Self {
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
            drawn: None,
            pruned_for: None,
            digests: Digests::default(),
        }
    }

    /// The decoded and the failed pictures of the last frame of `owner`'s
    /// view, by what the frame asked for. A picture whose bytes `images`,
    /// what the session holds, does not have has failed: nothing decodes
    /// it, so it never arrives.
    pub(crate) fn shown(
        &self,
        owner: &GadgetId,
        images: &ViewImages,
    ) -> Arc<HashMap<ImageRequest, ShownImage>> {
        let Some((drawn_owner, requests)) = &self.drawn else {
            return Arc::default();
        };
        if drawn_owner != owner {
            return Arc::default();
        }
        Arc::new(self.shown_of(owner, images, requests))
    }

    /// Whether the launcher holds `request` of `owner`'s view, decoded or
    /// failed, whichever frame asks.
    pub(crate) fn holds(
        &self,
        owner: &GadgetId,
        images: &ViewImages,
        request: &ImageRequest,
    ) -> bool {
        !self.shown_of(owner, images, [request]).is_empty()
    }

    /// The decoded and the failed pictures among `requests` of `owner`'s
    /// view, as [`ContentImages::shown`] tells them.
    fn shown_of<'r>(
        &self,
        owner: &GadgetId,
        images: &ViewImages,
        requests: impl IntoIterator<Item = &'r ImageRequest>,
    ) -> HashMap<ImageRequest, ShownImage> {
        let cache = self.caches.get(owner);
        requests
            .into_iter()
            .filter_map(|request| {
                let Some(key) = ContentKey::of(request, images, &self.digests) else {
                    return Some((request.clone(), ShownImage::Failed));
                };
                let shown = match cache?.peek(&key.cached())? {
                    ImageState::Ready(picture) => ShownImage::Ready(Arc::clone(picture)),
                    ImageState::Failed => ShownImage::Failed,
                    ImageState::Loading => return None,
                };
                Some((request.clone(), shown))
            })
            .collect()
    }

    /// Takes over what a frame of `owner`'s view drew, `requests` by tree
    /// path, and asks for the pictures it lacks. `last_drawn` holds what the
    /// frame before drew and takes up this one's. Returns whether this frame
    /// drew a picture as missing that the launcher holds, so that only
    /// another frame shows it.
    pub(crate) fn sync_with_frame(
        &mut self,
        owner: &GadgetId,
        images: &ViewImages,
        requests: Vec<(SharedString, ImageRequest)>,
        last_drawn: &mut HashMap<SharedString, ImageRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let drawn = owner::drawn_by_path(&requests);
        let late = !owner::drawn_late(last_drawn, &drawn, |request| {
            self.holds(owner, images, request)
        })
        .is_empty();
        *last_drawn = drawn;
        let requests = requests.into_iter().map(|(_, request)| request).collect();
        self.want(owner, images, requests, window, cx);
        late
    }

    /// A frame of `owner`'s view drew `requests`; the pictures it lacks are
    /// decoded, in the frame's order.
    pub(crate) fn want(
        &mut self,
        owner: &GadgetId,
        images: &ViewImages,
        requests: Vec<ImageRequest>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.prune(owner, images, window, cx);
        for request in &requests {
            let Some(key) = ContentKey::of(request, images, &self.digests) else {
                continue;
            };
            let cache = self.caches.entry(owner.clone()).or_insert_with(|| {
                // A key holds its source bytes, so they count too.
                ImageCache::with_budget_and_key_cost(self.cache_bytes, |key: &ContentKey| {
                    key.source.held_bytes()
                })
            });
            let waiting = (owner.clone(), key.clone());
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
        self.drawn = Some((owner.clone(), requests));
    }

    /// Drops `owner`'s pictures whose bytes `images`, what the session
    /// holds now, no longer holds in any buffer, once per new set of
    /// images: their keys would keep the bytes alive.
    fn prune(
        &mut self,
        owner: &GadgetId,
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
        self.digests.prune();
        let held: HashSet<Source> = images
            .values()
            .map(|picture| Source::of(picture, &self.digests))
            .collect();
        let holds = |key: &ContentKey| held.contains(&key.source);
        if let Some(cache) = self.caches.get_mut(owner) {
            cache.retain(holds, window, cx);
        }
        self.refused
            .retain(|(gadget, key)| gadget != owner || holds(key));
        // Dropping the task of a decode that waits for a place cancels it.
        self.decoding
            .retain(|(gadget, key), _| gadget != owner || holds(key));
    }

    /// Drops the stored pictures that nothing on screen holds any more,
    /// where `shown` is what the view and the inline view hold. Their
    /// handles go with them, so a view opened later asks the database
    /// again.
    pub(crate) fn release_stored(
        &mut self,
        shown: &[&ViewImages],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_screen: HashSet<usize> = shown
            .iter()
            .flat_map(|images| images.values())
            .filter_map(|picture| match picture {
                Picture::Stored(blob) => Some(Handle(Arc::clone(blob)).address()),
                Picture::Held(_) => None,
            })
            .collect();
        let keep = |key: &ContentKey| match &key.source {
            Source::Held(_) => true,
            Source::Stored(handle) => on_screen.contains(&handle.address()),
        };
        for cache in self.caches.values_mut() {
            cache.retain(keep, window, cx);
        }
        self.refused.retain(|(_, key)| keep(key));
        self.decoding.retain(|(_, key), _| keep(key));
        if self
            .pruned_for
            .as_ref()
            .is_some_and(|pruned| !shown.iter().any(|images| Arc::ptr_eq(pruned, images)))
        {
            self.pruned_for = None;
        }
    }

    /// The view sent a new tree: the pictures the pool refused are asked
    /// for again with its next frame.
    pub(crate) fn ask_refused_again(&mut self, cx: &mut Context<Self>) {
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
        owner: &GadgetId,
        pixels: u64,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> bool {
        let (start, used) = self.second.entry(owner.clone()).or_insert((now, 0));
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
        owner: &GadgetId,
        key: ContentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            .content_image(owner, key.source.picture(), key.box_px, key.fit, cx);
        let waiting = (owner.clone(), key.clone());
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
#[path = "content_images_tests.rs"]
mod tests;
