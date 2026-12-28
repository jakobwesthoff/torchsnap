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
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_ui_kit::Slot;

use gpui::{App, ImageFormat, RenderImage, Task};
use torchsnap_base::error::{Chain, SharedError};
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::images::image_pool::DecodeSource;
use torchsnap_ui::image::{DecodeRefusal, Fit, decode_box};

use crate::bridge::call::BlockingPool;
use crate::models::decode_job::{DECODE_TIMEOUT, Decoded, within};
use crate::ports::launcher::{LauncherPort, PostAction};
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

    /// Runs `slot` of `entry`. A job that panicked or was lost answers with
    /// the failure the footer shows.
    pub fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
        cx: &App,
    ) -> Task<Result<PostAction, SharedError>> {
        let port = self.port.clone();
        let entry = entry.clone();
        let job = self.pool.run(cx, move || port.execute(&entry, slot, stamp));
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
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
        cx: &App,
    ) -> Task<Result<PostAction, SharedError>> {
        let port = self.port.clone();
        let (owner, key) = (owner.clone(), key.to_owned());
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
        owner: &GadgetId,
        bytes: Arc<[u8]>,
        box_px: (u32, u32),
        fit: Fit,
        cx: &App,
    ) -> Task<ContentLoad> {
        let pool = self.decode_pool;
        let job = pool.run_decode(cx, DecodeSource::Gadget(owner.clone()), move || {
            decode_content(&bytes, box_px, fit)
        });
        let deadline = cx.background_executor().timer(self.icon_deadline);
        let owner = owner.clone();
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
#[path = "launcher_jobs_tests.rs"]
mod tests;
