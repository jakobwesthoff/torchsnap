// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::images::test_pictures::*;
use image::{DynamicImage, ImageFormat as Codec, RgbImage, Rgba, RgbaImage};
use torchsnap_base::blob::MemoryBlob;
use torchsnap_gadget_ui::images::ImageFormat;

fn described(bytes: Vec<u8>) -> Result<ImageInfo, ImageError> {
    info(&MemoryBlob::new(bytes), &whenever).expect("no read is stopped")
}

fn still(format: ImageFormat, width: u32, height: u32, has_alpha: bool) -> ImageInfo {
    ImageInfo::new(format, ImageSize { width, height }, has_alpha, 8, false)
}

/// 3 by 2 pixels, opaque but for the first.
fn see_through() -> DynamicImage {
    let mut picture = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
    picture.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
    picture.into()
}

#[test]
fn each_format_tells_its_size_alpha_and_bits() {
    let opaque = DynamicImage::new_rgb8(3, 2);
    for (codec, format) in [
        (Codec::Png, ImageFormat::Png),
        (Codec::Jpeg, ImageFormat::Jpeg),
        (Codec::WebP, ImageFormat::Webp),
        (Codec::Gif, ImageFormat::Gif),
        (Codec::Tiff, ImageFormat::Tiff),
        (Codec::Bmp, ImageFormat::Bmp),
    ] {
        assert_eq!(
            described(encoded(&opaque, codec)),
            Ok(still(format.clone(), 3, 2, false)),
            "{codec:?}"
        );
    }
    for (codec, format) in [
        (Codec::Png, ImageFormat::Png),
        (Codec::WebP, ImageFormat::Webp),
        (Codec::Gif, ImageFormat::Gif),
        (Codec::Tiff, ImageFormat::Tiff),
    ] {
        assert_eq!(
            described(encoded(&see_through(), codec)),
            Ok(still(format.clone(), 3, 2, true)),
            "{codec:?}"
        );
    }
}

#[test]
fn sixteen_bits_a_channel_are_told() {
    let png = encoded(&DynamicImage::new_rgb16(3, 2), Codec::Png);

    assert_eq!(described(png).map(|info| info.bits_per_channel), Ok(16));
}

#[test]
fn a_picture_its_camera_turned_has_its_sides_swapped() {
    let jpeg = turned_jpeg(&DynamicImage::new_rgb8(4, 2));

    assert_eq!(described(jpeg), Ok(still(ImageFormat::Jpeg, 2, 4, false)));
}

#[test]
fn more_than_one_frame_is_animated() {
    for (bytes, animated) in [(gif(1), false), (gif(2), true), (apng(), true)] {
        assert_eq!(described(bytes).map(|info| info.animated), Ok(animated));
    }
}

#[test]
fn what_is_no_picture_of_the_six_formats_is_refused() {
    let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
    // Starts as a BMP does, and the BMP decoder does not support the rest.
    let text = b"BM is how this text starts".to_vec();
    for bytes in [heic, Vec::new(), b"just some text".to_vec(), text] {
        assert_eq!(described(bytes), Err(ImageError::UnsupportedFormat));
    }
}

#[test]
fn a_broken_picture_is_an_error_with_its_reason() {
    let png = encoded(&DynamicImage::new_rgb8(3, 2), Codec::Png);

    let refused = described(png[..20].to_vec());

    assert!(matches!(refused, Err(ImageError::Other(_))), "{refused:?}");
}

#[test]
fn a_jpeg_tells_its_header_without_the_rest() {
    let jpeg = encoded(&DynamicImage::new_rgb8(64, 64), Codec::Jpeg);
    // Past the headers, which end where the scan starts.
    let scan = jpeg
        .windows(2)
        .position(|pair| pair == [0xff, 0xda])
        .expect("a JPEG has a scan");

    let info = described(jpeg[..scan + 16].to_vec());

    assert_eq!(info, Ok(still(ImageFormat::Jpeg, 64, 64, false)));
}

/// The decoder holds a chunk before it reads it, so the bound has to be set
/// before the header is read.
#[test]
fn a_header_that_needs_more_than_the_bound_is_refused() {
    let png = png_with_profile(100 * 1024);
    let failure = OnceLock::new();
    let blob = MemoryBlob::new(png);

    let within = describe(
        &blob,
        &whenever,
        &failure,
        INFO_MAX_ALLOC_BYTES,
        INFO_MAX_JPEG_BYTES,
    );
    let refused = describe(&blob, &whenever, &failure, 4 * 1024, INFO_MAX_JPEG_BYTES);

    assert_eq!(within, Ok(still(ImageFormat::Png, 3, 2, false)));
    assert_eq!(refused, Err(ImageError::TooLarge));
}

/// What `transform` opens its pictures with, too.
#[test]
fn a_decoder_reads_the_header_within_its_bound() {
    let blob = MemoryBlob::new(png_with_profile(100 * 1024));
    let failure = OnceLock::new();
    let reader = BlobReader::new(&blob, &whenever, &failure);

    let opened = decoder(image::ImageFormat::Png, reader, 4 * 1024);

    assert_eq!(opened.err(), Some(ImageError::TooLarge));
}

#[test]
fn a_jpeg_is_read_up_to_its_bound_only() {
    // Coloured noise, so that the pixels after the header take many bytes.
    let noise = RgbImage::from_fn(32, 32, |x, y| {
        image::Rgb([(x * 37 + y * 91) as u8, (x * 11) as u8, (y * 53) as u8])
    });
    let jpeg = encoded(&noise.into(), Codec::Jpeg);
    let scan = jpeg
        .windows(2)
        .position(|marker| marker == [0xff, 0xda])
        .expect("a JPEG starts its pixels with this marker");
    let bound = scan as u64 + 16;
    let blob = FailingBlob::stopped(jpeg, bound);
    let failure = OnceLock::new();

    let info = describe(&blob, &whenever, &failure, INFO_MAX_ALLOC_BYTES, bound);

    assert_eq!(info.expect("the header is within the bound").size.width, 32);
    assert!(failure.get().is_none(), "{:?}", failure.get());
}

#[test]
fn a_panic_of_a_decoder_is_an_error() {
    let refused = info(&PanickingBlob, &whenever).expect("no read is stopped");

    assert_eq!(
        refused,
        Err(ImageError::Other("the decoder failed".to_owned()))
    );
}

#[test]
fn a_stopped_read_ends_the_call_and_a_gone_blob_is_an_error() {
    let png = encoded(&DynamicImage::new_rgb8(3, 2), Codec::Png);
    for stops_at in [0, 16] {
        let stopped = FailingBlob::stopped(png.clone(), stops_at);
        assert_eq!(info(&stopped, &whenever), Err(ReadStopped), "{stops_at}");
    }

    let gone = FailingBlob::gone(png, 16);
    assert_eq!(
        info(&gone, &whenever),
        Ok(Err(ImageError::Other(
            "the content can no longer be read".to_owned()
        )))
    );
}
