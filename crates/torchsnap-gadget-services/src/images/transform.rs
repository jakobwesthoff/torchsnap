// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turns a picture into a new file: another format, a smaller size or both.
//! The first frame is decoded, brought to 8 bits a channel, scaled, turned as
//! its camera noted and encoded.

use std::borrow::Cow;
use std::io::Cursor;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, RgbImage, RgbaImage};
use torchsnap_base::blob::{Blob, BlobError, BlobReader, ReadBounds};
use torchsnap_gadget_ui::images::{ImageError, ImageSize, OutputFormat, Rgb};

use super::source::{catching_panics, decoder, recognise, refusal, turns_sideways};

/// The longest side WebP can store.
const MAX_WEBP_SIDE: u32 = 16_383;

/// How large a picture may be to be transformed. All but the file's size is
/// told by the header, before anything is decoded.
#[derive(Debug, Clone, Copy)]
pub struct ImageLimits {
    pub max_side: u32,
    pub max_pixels: u64,
    /// Bytes of the decoded pixels, which catches 16 bits a channel.
    pub max_decoded_bytes: u64,
    /// Bytes of a JPEG file, whose decoder holds all of it.
    pub max_jpeg_bytes: u64,
}

impl ImageLimits {
    pub const DEFAULT: Self = Self {
        // What a view draws as a PNG.
        max_side: 16_384,
        // 64 megapixels, which covers cameras of 48 to 61 MP.
        max_pixels: 64 * 1024 * 1024,
        max_decoded_bytes: 256 * 1024 * 1024,
        max_jpeg_bytes: 128 * 1024 * 1024,
    };
}

/// A new picture file.
#[derive(Debug, PartialEq, Eq)]
pub struct Transformed {
    pub bytes: Vec<u8>,
    pub size: ImageSize,
}

/// The picture in `blob` written as `output`, within `fit_within` when given
/// and never larger than the source.
///
/// `bounds` gives the bounds of each read. A set `abort` ends the work before
/// its next step; a decode or an encode that has begun runs to its end.
pub fn transform(
    blob: &dyn Blob,
    output: OutputFormat,
    fit_within: Option<ImageSize>,
    limits: &ImageLimits,
    bounds: &dyn Fn() -> ReadBounds,
    abort: &AtomicBool,
) -> Result<Transformed, ImageError> {
    let failure = OnceLock::new();
    let transformed = catching_panics(|| {
        let picture = decode(blob, limits, bounds, abort, &failure)?;
        let scaled = scale_and_turn(picture, fit_within);
        go_on(abort)?;
        encode(&scaled, output)
    });
    match failure.get() {
        Some(error) => Err(ImageError::Other(error.to_string())),
        None => transformed,
    }
}

fn go_on(abort: &AtomicBool) -> Result<(), ImageError> {
    if abort.load(Ordering::Relaxed) {
        return Err(ImageError::Other("the transformation was ended".to_owned()));
    }
    Ok(())
}

/// The first frame, 8 bits a channel, as stored, with the turn it needs.
struct Decoded {
    picture: DynamicImage,
    orientation: Orientation,
}

fn decode(
    blob: &dyn Blob,
    limits: &ImageLimits,
    bounds: &dyn Fn() -> ReadBounds,
    abort: &AtomicBool,
    failure: &OnceLock<BlobError>,
) -> Result<Decoded, ImageError> {
    go_on(abort)?;
    let (_, codec) = recognise(BlobReader::new(blob, bounds, failure))?;
    if codec == image::ImageFormat::Jpeg && blob.size_bytes() > limits.max_jpeg_bytes {
        return Err(ImageError::TooLarge);
    }

    // Twice the pixels, as a GIF needs its canvas and a frame.
    let max_alloc = limits.max_decoded_bytes.saturating_mul(2);
    let reader = BlobReader::new(blob, bounds, failure);
    let mut header = decoder(codec, reader, max_alloc)?;
    let (width, height) = header.dimensions();
    if width.max(height) > limits.max_side
        || u64::from(width) * u64::from(height) > limits.max_pixels
        || header.total_bytes() > limits.max_decoded_bytes
    {
        return Err(ImageError::TooLarge);
    }
    let orientation = header.orientation().unwrap_or(Orientation::NoTransforms);

    go_on(abort)?;
    let picture = DynamicImage::from_decoder(header).map_err(refusal)?;
    go_on(abort)?;
    let picture = if picture.color().has_alpha() {
        DynamicImage::ImageRgba8(picture.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(picture.into_rgb8())
    };
    Ok(Decoded {
        picture,
        orientation,
    })
}

/// Scales before turning, so that only the small picture is turned.
fn scale_and_turn(decoded: Decoded, fit_within: Option<ImageSize>) -> DynamicImage {
    let Decoded {
        mut picture,
        orientation,
    } = decoded;
    if let Some(bounds) = fit_within {
        // The bounds are those of the turned picture.
        let (max_width, max_height) = if turns_sideways(orientation) {
            (bounds.height, bounds.width)
        } else {
            (bounds.width, bounds.height)
        };
        if picture.width() > max_width || picture.height() > max_height {
            let (width, height) = fitted(picture.width(), picture.height(), max_width, max_height);
            picture = scaled(picture, width, height);
        }
    }
    picture.apply_orientation(orientation);
    picture
}

/// The picture at a smaller size. With transparency the colours are weighted
/// by their alpha while the pixels are averaged, so the colour a transparent
/// pixel hides does not show at the edges.
fn scaled(picture: DynamicImage, width: u32, height: u32) -> DynamicImage {
    if !picture.color().has_alpha() {
        return picture.thumbnail_exact(width, height);
    }
    let mut weighted = picture.into_rgba8();
    for pixel in weighted.pixels_mut() {
        let alpha = u32::from(pixel.0[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut small = DynamicImage::ImageRgba8(weighted)
        .thumbnail_exact(width, height)
        .into_rgba8();
    for pixel in small.pixels_mut() {
        let alpha = u32::from(pixel.0[3]);
        if alpha == 0 {
            continue;
        }
        for channel in &mut pixel.0[..3] {
            let plain = (u32::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = u8::try_from(plain).unwrap_or(u8::MAX);
        }
    }
    DynamicImage::ImageRgba8(small)
}

/// The largest size of the picture's proportions within the bounds, with at
/// least one pixel a side.
fn fitted(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let side = |length: u32, numerator: u32, denominator: u32| {
        let scaled = u64::from(length) * u64::from(numerator) / u64::from(denominator);
        u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
    };
    if u64::from(max_width) * u64::from(height) <= u64::from(max_height) * u64::from(width) {
        (max_width, side(height, max_width, width))
    } else {
        (side(width, max_height, height), max_height)
    }
}

fn encode(picture: &DynamicImage, output: OutputFormat) -> Result<Transformed, ImageError> {
    let size = ImageSize {
        width: picture.width(),
        height: picture.height(),
    };
    let webp = matches!(
        output,
        OutputFormat::WebpLossless | OutputFormat::WebpLossy(_)
    );
    if webp && size.width.max(size.height) > MAX_WEBP_SIDE {
        return Err(ImageError::TooLarge);
    }

    let mut file = Cursor::new(Vec::new());
    match output {
        OutputFormat::Png => picture.write_to(&mut file, image::ImageFormat::Png),
        OutputFormat::Tiff => picture.write_to(&mut file, image::ImageFormat::Tiff),
        OutputFormat::WebpLossless => picture.write_to(&mut file, image::ImageFormat::WebP),
        OutputFormat::Jpeg(options) => on_background(picture, options.background)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut file, options.quality)),
        OutputFormat::WebpLossy(quality) => {
            return Ok(Transformed {
                bytes: lossy_webp(picture, quality)?,
                size,
            });
        }
    }
    .map_err(refusal)?;
    Ok(Transformed {
        bytes: file.into_inner(),
        size,
    })
}

/// The picture over `background`, as JPEG has no transparency.
fn on_background(picture: &DynamicImage, background: Rgb) -> Cow<'_, RgbImage> {
    if !picture.color().has_alpha() {
        return picture
            .as_rgb8()
            .map_or_else(|| Cow::Owned(picture.to_rgb8()), Cow::Borrowed);
    }
    let background = [background.red, background.green, background.blue];
    let source = rgba8(picture);
    Cow::Owned(RgbImage::from_fn(
        source.width(),
        source.height(),
        |x, y| {
            let pixel = source.get_pixel(x, y).0;
            let alpha = u32::from(pixel[3]);
            image::Rgb(std::array::from_fn(|channel| {
                let mixed = u32::from(pixel[channel]) * alpha
                    + u32::from(background[channel]) * (255 - alpha);
                // Rounded to the nearest, so a mix of equal colours stays.
                ((mixed + 127) / 255) as u8
            }))
        },
    ))
}

/// The pixels as RGBA, copied only when the picture holds another layout.
fn rgba8(picture: &DynamicImage) -> Cow<'_, RgbaImage> {
    picture
        .as_rgba8()
        .map_or_else(|| Cow::Owned(picture.to_rgba8()), Cow::Borrowed)
}

/// A lossy WebP, which the `image` crate cannot write.
fn lossy_webp(picture: &DynamicImage, quality: u8) -> Result<Vec<u8>, ImageError> {
    let pixels = rgba8(picture);
    let too_large = |_| ImageError::TooLarge;
    let width = i32::try_from(pixels.width()).map_err(too_large)?;
    let height = i32::try_from(pixels.height()).map_err(too_large)?;
    let stride = width.checked_mul(4).ok_or(ImageError::TooLarge)?;

    let mut output = std::ptr::null_mut();
    // SAFETY: `pixels` holds `height` rows of `stride` bytes, `width` RGBA
    // pixels each, and is only read. `output` is a place for one pointer.
    let length = unsafe {
        libwebp_sys::WebPEncodeRGBA(
            pixels.as_raw().as_ptr(),
            width,
            height,
            stride,
            f32::from(quality),
            &mut output,
        )
    };
    if length == 0 || output.is_null() {
        return Err(ImageError::Other("the WebP encoder failed".to_owned()));
    }
    // SAFETY: the encoder returned a buffer of `length` bytes at `output`,
    // which is copied out and then freed once, with libwebp's own free.
    let bytes = unsafe { std::slice::from_raw_parts(output, length) }.to_vec();
    unsafe { libwebp_sys::WebPFree(output.cast()) };
    Ok(bytes)
}

#[cfg(test)]
#[path = "transform_tests.rs"]
mod tests;
