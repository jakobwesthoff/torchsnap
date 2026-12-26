// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Previews of stored clipboard images
//
// The clipboard keeps images as full-size PNG files, and a
// screenshot can be far over the 8 MiB the host takes for one
// image. The detail shows a PNG of at most 2048 pixels on the
// long side instead, stepped down to 1448 and then 1024 while
// it is still over the cap.
//
// The decode runs on the shared image pool, in the clipboard's
// share, never on the view's lane: a hostile file in the
// history can hang a pool thread, which the pool bounds, but
// not the lane or a core thread. A waiter on core's runtime
// turns every way the job can end into a preview or into none,
// so a detail never waits for ever.
// =========================================================

use std::future::Future;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use tokio::sync::oneshot::error::TryRecvError;
use torchsnap_gadget_ui::limits::MAX_IMAGE_BYTES;

use torchsnap_gadget_services::images::image_pool::{DecodeSource, ImagePool, PoolJob};

use super::schema::ID;

/// The long sides a preview tries, largest first, until its PNG fits the
/// byte cap. Each step halves the pixel count.
const PREVIEW_SIDES: [u32; 3] = [2048, 1448, 1024];

/// The largest side the decoder takes. The clipboard writes these files
/// itself from the pasteboard, so the bound is well above a real screen
/// and only stops a file that claims a size no screen has.
const MAX_DECODE_SIDE: u32 = 16_384;

/// The most the decoder allocates for one image: a 6016 x 3384
/// screenshot takes 81 MB as RGBA.
const MAX_DECODE_ALLOC_BYTES: u64 = 256 * 1024 * 1024;

/// A PNG small enough for the host, and the size of the stored image.
#[derive(Clone)]
pub(super) struct Preview {
    pub png: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

/// `width` x `height` scaled down so the long side is at most `long`;
/// unchanged when it fits. The short side is rounded and at least 1.
pub(super) fn preview_size(width: u32, height: u32, long: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= long {
        return (width, height);
    }
    let scale = |side: u32| {
        let scaled = (f64::from(side) * f64::from(long) / f64::from(longest)).round();
        // The scaled side is at most `long`, a `u32`.
        (scaled as u32).max(1)
    };
    if width >= height {
        (long, scale(height))
    } else {
        (scale(width), long)
    }
}

/// The preview of the PNG file at `path`, within the host's per-image cap.
pub(super) fn read_preview(path: &Path) -> Result<Preview> {
    read_preview_within(path, MAX_IMAGE_BYTES)
}

fn read_preview_within(path: &Path, max_bytes: u64) -> Result<Preview> {
    let reader = || -> Result<ImageReader<std::io::BufReader<std::fs::File>>> {
        let mut reader = ImageReader::open(path).context("open the stored image")?;
        reader.set_format(ImageFormat::Png);
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_DECODE_SIDE);
        limits.max_image_height = Some(MAX_DECODE_SIDE);
        limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
        reader.limits(limits);
        Ok(reader)
    };
    let (width, height) = reader()?
        .into_dimensions()
        .context("read the size of the stored image")?;

    // A stored PNG that already fits goes out as it is: the host decodes it
    // within its own limits anyway.
    let file_bytes = std::fs::metadata(path)
        .context("read the size of the stored file")?
        .len();
    let fits = width.max(height) <= PREVIEW_SIDES[0];
    if fits && file_bytes <= max_bytes {
        let png = std::fs::read(path).context("read the stored image")?;
        return Ok(Preview {
            png: png.into(),
            width,
            height,
        });
    }

    let image = reader()?.decode().context("decode the stored image")?;
    for side in PREVIEW_SIDES {
        let (preview_width, preview_height) = preview_size(width, height, side);
        let png = encode_preview(&image, preview_width, preview_height)?;
        if png.len() as u64 <= max_bytes {
            return Ok(Preview {
                png: png.into(),
                width,
                height,
            });
        }
    }
    anyhow::bail!(
        "the preview of {width} x {height} pixels is over {max_bytes} bytes even at {} pixels",
        PREVIEW_SIDES[PREVIEW_SIDES.len() - 1]
    )
}

/// `image` scaled to `width` x `height` as a PNG.
fn encode_preview(image: &DynamicImage, width: u32, height: u32) -> Result<Vec<u8>> {
    let scaled = image.resize_exact(width, height, FilterType::Triangle);
    let mut png = Vec::new();
    scaled
        .write_to(Cursor::new(&mut png), ImageFormat::Png)
        .context("encode the preview")?;
    Ok(png)
}

// =========================================================
// The decode on the image pool
// =========================================================

/// Makes the preview of a stored file.
pub(super) type Decode = Arc<dyn Fn(&Path) -> Result<Preview> + Send + Sync>;

/// A future that ends when a waiter stops waiting for its preview.
pub(super) type Deadline = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Where previews are decoded and how long they are waited for.
pub(super) struct Previews {
    pool: &'static ImagePool,
    decode: Decode,
    deadline: Deadline,
}

impl Previews {
    /// The shared image pool, the bounded decode, and the pool's own
    /// time after which it counts a job as hung.
    pub(super) fn system() -> Self {
        Self {
            pool: ImagePool::shared(),
            decode: Arc::new(read_preview),
            deadline: Arc::new(|| {
                Box::pin(tokio::time::sleep(
                    torchsnap_gadget_services::images::image_pool::HUNG_THRESHOLD,
                ))
            }),
        }
    }

    #[cfg(test)]
    pub(super) fn new(pool: &'static ImagePool, decode: Decode, deadline: Deadline) -> Self {
        Self {
            pool,
            decode,
            deadline,
        }
    }

    /// Decode the preview of `path` on the pool and hand it to `done`, or
    /// `None` when the decode fails, panics, is dropped by the pool or
    /// outlasts the deadline. `None` when the pool refuses the job; `done`
    /// is then never called. Dropping the returned job cancels it: `done`
    /// does not hear of the cancelled decode, and only a call already on its
    /// way still arrives.
    pub(super) fn start(
        &self,
        path: PathBuf,
        done: impl FnOnce(Option<Preview>) + Send + 'static,
    ) -> Option<PreviewJob> {
        // The job's own channel ends without a value when the job panics
        // or the pool drops it unrun, so the waiter tells both from an
        // answer without the pool's `JobEnd`.
        let (answer, answered) = tokio::sync::oneshot::channel();
        let decode = Arc::clone(&self.decode);
        let job = self
            .pool
            .spawn_for(DecodeSource::Gadget(ID.clone()), move || {
                torchsnap_base::best_effort::discard(
                    answer.send(decode(&path)),
                    "the waiter may have stopped",
                );
            })
            .ok()?;
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let deadline = (self.deadline)();
        let pool = self.pool;
        torchsnap_base::runtime::spawn(async move {
            let preview = tokio::select! {
                biased;
                _ = &mut stopped => return,
                answer = answered => match answer {
                    Ok(Ok(preview)) => Some(preview),
                    Ok(Err(error)) => {
                        log::warn!("clipboard: no preview: {error:#}");
                        None
                    }
                    Err(_) => None,
                },
                () = deadline => {
                    // Best effort: the pool marks the job hung only once it
                    // ran its own hung time, not counting its queue time.
                    pool.check_overdue();
                    None
                }
            };
            // A dropped job also drops its closure, which ends the answer's
            // channel. That can happen between the look at `stopped` and the
            // one at `answered`, and it is no failed decode. The job drops
            // `stop` before it cancels, so the stop is visible here.
            if matches!(stopped.try_recv(), Err(TryRecvError::Closed)) {
                return;
            }
            done(preview);
        });
        Some(PreviewJob {
            job,
            stop: Some(stop),
        })
    }
}

/// A preview the pool decodes. Dropping it cancels the job, which never
/// runs when no thread took it yet.
pub(super) struct PreviewJob {
    job: PoolJob<()>,
    /// Dropped before the job is cancelled, which tells the waiter to stop.
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for PreviewJob {
    fn drop(&mut self) {
        drop(self.stop.take());
        self.job.cancel();
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
