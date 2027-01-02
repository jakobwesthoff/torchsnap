// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `LauncherJobs`: the launcher's way onto the thread pools. The port calls
//! that run gadget code, or read and decode bytes a gadget supplied, block,
//! so the launcher asks for them here and awaits a task.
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
use std::time::{Duration, Instant};
use torchsnap_base::blob::{Blob, BlobError, ReadBounds};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::{App, ImageFormat, RenderImage, Task};
use torchsnap_base::console::urls_without_secrets;
use torchsnap_base::error::{Chain, SharedError};
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::images::image_pool::DecodeSource;
use torchsnap_ui::image::{DecodeRefusal, Fit, decode_box};

use crate::bridge::call::BlockingPool;
use crate::ports::launcher::{ActionAnswer, LauncherPort, Picture};
use crate::services::decode_job::{DECODE_TIMEOUT, Decoded, within};
use crate::services::gadget_icon;
use crate::services::icons;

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
    /// The image pool had no place for the decode, it waited in the queue
    /// until the deadline, or a stored blob was not read in time. Asking
    /// again once a place frees may work.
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
            icon_deadline: DECODE_TIMEOUT,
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
            pool: BlockingPool::TEST_EXECUTOR,
            decode_pool: BlockingPool::TEST_EXECUTOR,
            ..self
        }
    }

    /// Runs `slot` of `entry`.
    pub fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: UserStamp,
        cx: &App,
    ) -> Task<Result<ActionAnswer, SharedError>> {
        let address = entry.clone();
        self.run_action(&entry.gadget, entry.item.as_str(), cx, move |port| {
            port.execute(&address, slot, stamp)
        })
    }

    /// Runs `slot` of the inline view `owner`/`key` shown as `serial`.
    pub fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
        cx: &App,
    ) -> Task<Result<ActionAnswer, SharedError>> {
        let (gadget, view) = (owner.clone(), key.to_owned());
        self.run_action(owner, key, cx, move |port| {
            port.execute_inline(&gadget, &view, serial, slot, stamp)
        })
    }

    /// Runs `action`, which belongs to `item` of `gadget`, on the pool. A job
    /// that panicked or was lost is a failure like any other for the caller.
    /// It is logged here, as the host, which records all others, never
    /// finished the call.
    fn run_action(
        &self,
        gadget: &GadgetId,
        item: &str,
        cx: &App,
        action: impl FnOnce(&dyn LauncherPort) -> Result<ActionAnswer, SharedError> + Send + 'static,
    ) -> Task<Result<ActionAnswer, SharedError>> {
        let port = self.port.clone();
        let job = self.pool.run(cx, move || action(&*port));
        let (gadget, item) = (gadget.clone(), urls_without_secrets(item));
        cx.background_executor().spawn(async move {
            job.await.unwrap_or_else(|failure| {
                log::warn!(
                    gadget:% = gadget, entry:% = item, reason:% = Chain(&failure); "Could not run an action of {item}: {}",
                    Chain(&failure)
                );
                Err(SharedError::from(
                    anyhow::Error::new(failure).context("Could not run the action"),
                ))
            })
        })
    }

    /// The `picture` of a view of the gadget `owner`, decoded to fit a box
    /// of `box_px` pixels, on the image pool in the gadget's share, with the
    /// deadline icons have. A stored blob is read there too. A picture that
    /// cannot be read or decoded is logged with its gadget.
    pub fn content_image(
        &self,
        owner: &GadgetId,
        picture: Picture,
        box_px: (u32, u32),
        fit: Fit,
        cx: &App,
    ) -> Task<ContentLoad> {
        let pool = self.decode_pool;
        let job = pool.run_decode(cx, DecodeSource::Gadget(owner.clone()), move || {
            // A failure with no reason is one nobody needs to hear of.
            let decode = |bytes: &[u8]| decode_content(bytes, box_px, fit).map_err(Some);
            match picture {
                Picture::Held(bytes) => decode(&bytes).map(Some),
                Picture::Stored(blob) => match read_whole(&*blob) {
                    Ok(bytes) => decode(&bytes).map(Some),
                    Err(BlobError::Stopped) => Ok(None),
                    // Deleted before it was read, as a gadget may at any time.
                    Err(BlobError::Gone) => Err(None),
                    Err(error) => Err(Some(error.to_string())),
                },
            }
        });
        let deadline = cx.background_executor().timer(self.icon_deadline);
        let owner = owner.clone();
        cx.background_executor().spawn(async move {
            let outcome = within(job, deadline).await;
            if matches!(outcome, Decoded::Overran | Decoded::Unavailable) {
                pool.check_overdue();
            }
            match outcome {
                Decoded::Done(Ok(Some(picture))) => ContentLoad::Ready(Arc::new(picture)),
                Decoded::Done(Ok(None)) => ContentLoad::Unavailable,
                Decoded::Done(Err(why)) => {
                    match why {
                        Some(why) => {
                            log::warn!(gadget:% = owner, reason:% = why; "Could not draw a picture of the gadget: {why}");
                        }
                        None => log::debug!(gadget:% = owner; "Skipped a picture of the gadget: it is gone"),
                    }
                    ContentLoad::Failed
                }
                Decoded::Failed(failure) => {
                    log::warn!(
                        gadget:% = owner, reason:% = Chain(&failure); "Could not decode a picture of the gadget: {}",
                        Chain(&failure)
                    );
                    ContentLoad::Failed
                }
                Decoded::Overran => {
                    log::warn!(
                        gadget:% = owner; "Gave up decoding a picture of the gadget: it did not end. It is not decoded again."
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
    /// in one job. An icon the host's icon cache encoded runs on core's
    /// pool. Every other one, since a gadget chose what it holds, runs on
    /// the image pool, with a deadline from submission on, in the share the
    /// port names for it and `owner`, the gadget whose row shows it.
    pub fn icon(
        &self,
        owner: &GadgetId,
        request: EntryIcon,
        pixel_size: u32,
        cx: &App,
    ) -> Task<IconLoad> {
        let port = self.port.clone();
        let pool = if matches!(request, EntryIcon::Cached(_)) {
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
                    log::warn!(reason:% = Chain(&failure); "Could not load an icon: {}", Chain(&failure));
                    IconLoad::Failed
                }
                Decoded::Overran => {
                    log::warn!("Gave up decoding an icon: it did not end. The picture is not decoded again.");
                    IconLoad::Failed
                }
                Decoded::Unavailable => {
                    log::warn!("Could not decode an icon in time: the image pool is busy");
                    IconLoad::Unavailable
                }
            }
        })
    }
}

/// How long the read of a stored blob may take, below the time the image
/// pool gives a decode.
const BLOB_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// The content of `blob`, or [`BlobError::Stopped`] once
/// [`BLOB_READ_TIMEOUT`] is over.
fn read_whole(blob: &dyn Blob) -> Result<Vec<u8>, BlobError> {
    let bounds = ReadBounds {
        deadline: Instant::now() + BLOB_READ_TIMEOUT,
        abort: None,
    };
    let size = blob.size_bytes();
    // The intake refuses a picture over the 64 MiB it may have, so the size
    // is safe to reserve.
    let mut bytes = Vec::with_capacity(size as usize);
    while (bytes.len() as u64) < size {
        // In pieces, so that other statements of the database get their turn
        // between them.
        let piece = blob.read_at(bytes.len() as u64, BLOB_PIECE_BYTES, &bounds)?;
        if piece.is_empty() {
            return Err(BlobError::Failed(
                "the blob ends before its size".to_owned(),
            ));
        }
        bytes.extend_from_slice(&piece);
    }
    Ok(bytes)
}

/// What one read of a stored blob asks for.
const BLOB_PIECE_BYTES: usize = 1024 * 1024;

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
#[path = "launcher_jobs_tests.rs"]
mod tests;
