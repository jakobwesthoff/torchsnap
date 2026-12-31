// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a picture's file says about it, read without decoding its pixels.

use std::sync::OnceLock;

use image::ImageDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use torchsnap_base::blob::{Blob, BlobError, BlobReader, ReadBounds};
use torchsnap_gadget_ui::images::{ImageError, ImageInfo, ImageSize};

use super::source::{catching_panics, decoder, recognise, refusal, stream, turns_sideways};

/// The bound [`info`] gives a decoder. A header needs little, but a file can
/// make a decoder hold compressed data that grows far past its own size.
const INFO_MAX_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

/// How much of a JPEG [`info`] shows its decoder, which holds all it is
/// given. Cameras put maps of a few MiB in front of the picture's header.
const INFO_MAX_JPEG_BYTES: u64 = 16 * 1024 * 1024;

/// A read that did not end within its bounds, which ends the gadget's call.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the read of the picture was stopped")]
pub struct ReadStopped;

/// What the file in `blob` says about its picture. `bounds` gives the bounds
/// of each read.
///
/// A panic of a decoder is an [`ImageError::Other`], so one broken picture
/// does not take the gadget down.
pub fn info(
    blob: &dyn Blob,
    bounds: &dyn Fn() -> ReadBounds,
) -> Result<Result<ImageInfo, ImageError>, ReadStopped> {
    let failure = OnceLock::new();
    let described = catching_panics(|| {
        describe(
            blob,
            bounds,
            &failure,
            INFO_MAX_ALLOC_BYTES,
            INFO_MAX_JPEG_BYTES,
        )
    });
    match failure.get() {
        Some(BlobError::Stopped) => Err(ReadStopped),
        // A decoder that goes on after a failed read may still answer.
        Some(error) => Ok(Err(ImageError::Other(error.to_string()))),
        None => Ok(described),
    }
}

fn describe(
    blob: &dyn Blob,
    bounds: &dyn Fn() -> ReadBounds,
    failure: &OnceLock<BlobError>,
    max_alloc: u64,
    max_jpeg_bytes: u64,
) -> Result<ImageInfo, ImageError> {
    let reader = || BlobReader::new(blob, bounds, failure);
    let (format, codec) = recognise(reader())?;
    let start = match codec {
        image::ImageFormat::Jpeg => reader().ending_at(max_jpeg_bytes),
        _ => reader(),
    };

    let mut header = decoder(codec, start, max_alloc)?;
    let (mut width, mut height) = header.dimensions();
    let color = header.color_type();
    let mut has_alpha = color.has_alpha();
    let bits_per_channel = (color.bytes_per_pixel() / color.channel_count()) * 8;
    // A broken note of the orientation leaves the picture as it is stored.
    let orientation = header.orientation().unwrap_or(Orientation::NoTransforms);
    if turns_sideways(orientation) {
        std::mem::swap(&mut width, &mut height);
    }
    drop(header);

    let animated = match codec {
        image::ImageFormat::Png => {
            let mut limits = image::Limits::no_limits();
            limits.max_alloc = Some(max_alloc);
            PngDecoder::with_limits(stream(reader()), limits)
                .and_then(|png| png.is_apng())
                .map_err(refusal)?
        }
        image::ImageFormat::WebP => WebPDecoder::new(stream(reader()))
            .map_err(refusal)?
            .has_animation(),
        image::ImageFormat::Gif => {
            let frames = gif_frames(reader())?;
            // The decoder gives every GIF an alpha channel. What the file
            // stores is a transparent colour of a frame.
            has_alpha = frames.first_is_transparent;
            frames.more_than_one
        }
        _ => false,
    };

    Ok(ImageInfo::new(
        format,
        ImageSize { width, height },
        has_alpha,
        bits_per_channel,
        animated,
    ))
}

struct GifFrames {
    first_is_transparent: bool,
    more_than_one: bool,
}

/// Reads the headers of a GIF's first two frames and skips their pixels.
fn gif_frames(reader: BlobReader) -> Result<GifFrames, ImageError> {
    let broken = |error: gif::DecodingError| ImageError::Other(error.to_string());
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut gif = options.read_info(stream(reader)).map_err(broken)?;
    let first_is_transparent = gif
        .next_frame_info()
        .map_err(broken)?
        .is_some_and(|frame| frame.transparent.is_some());
    Ok(GifFrames {
        first_is_transparent,
        // What follows the first frame may be broken. The picture still has
        // that one frame.
        more_than_one: matches!(gif.next_frame_info(), Ok(Some(_))),
    })
}

#[cfg(test)]
#[path = "info_tests.rs"]
mod tests;
