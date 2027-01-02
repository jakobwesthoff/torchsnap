// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What `info` and `transform` need to open a picture: telling the format of
//! a blob, a decoder over it and what its failure means to the gadget.

use std::io::{BufReader, Read};

use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};
use torchsnap_base::blob::BlobReader;
use torchsnap_gadget_ui::images::{ImageError, ImageFormat};

/// Enough of a file to tell its format.
const SIGNATURE_BYTES: u64 = 32;

/// What a read of a picture through the blob takes at once.
const BUFFER_BYTES: usize = 64 * 1024;

/// Runs a decoder's work, whose panic on broken content is an error here.
pub(crate) fn catching_panics<T>(
    work: impl FnOnce() -> Result<T, ImageError>,
) -> Result<T, ImageError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        torchsnap_base::panics::recovering(work)
    }))
    .unwrap_or_else(|_| {
        log::warn!("Could not decode a picture: its decoder panicked");
        Err(ImageError::Other("the decoder failed".to_owned()))
    })
}

/// The format of the content, told by its first bytes.
pub(crate) fn recognise(
    reader: BlobReader<'_>,
) -> Result<(ImageFormat, image::ImageFormat), ImageError> {
    let mut start = Vec::new();
    reader
        .take(SIGNATURE_BYTES)
        .read_to_end(&mut start)
        .map_err(|error| ImageError::Other(error.to_string()))?;
    let format = image::guess_format(&start).map_err(|_unknown| ImageError::UnsupportedFormat)?;
    let named = match format {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        _ => return Err(ImageError::UnsupportedFormat),
    };
    Ok((named, format))
}

pub(crate) fn stream<'a>(reader: BlobReader<'a>) -> BufReader<BlobReader<'a>> {
    BufReader::with_capacity(BUFFER_BYTES, reader)
}

/// The decoder of `format`, given a bound of `max_alloc` bytes before it
/// reads the header.
///
/// The PNG decoder holds to the bound from the header on. The WebP decoder
/// does not: a crafted file can make it allocate the size its Exif chunk
/// claims, up to 4 GiB, before it fails at the end of the file.
pub(crate) fn decoder<'a>(
    format: image::ImageFormat,
    reader: BlobReader<'a>,
    max_alloc: u64,
) -> Result<impl ImageDecoder + 'a, ImageError> {
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(max_alloc);
    let mut picture = ImageReader::with_format(stream(reader), format);
    picture.limits(limits);
    picture.into_decoder().map_err(refusal)
}

/// What a decoder's or an encoder's failure means to the gadget.
pub(crate) fn refusal(error: image::ImageError) -> ImageError {
    match error {
        image::ImageError::Unsupported(_) => ImageError::UnsupportedFormat,
        image::ImageError::Limits(_) => ImageError::TooLarge,
        other => ImageError::Other(other.to_string()),
    }
}

/// Whether showing a picture of this orientation swaps its sides.
pub(crate) fn turns_sideways(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}
