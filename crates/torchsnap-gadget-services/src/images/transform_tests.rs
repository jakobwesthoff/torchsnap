// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::images::test_pictures::*;
use image::{ImageFormat as Codec, RgbImage, Rgba, RgbaImage};
use torchsnap_base::blob::MemoryBlob;
use torchsnap_gadget_ui::images::JpegOptions;

const RED: Rgb = Rgb {
    red: 255,
    green: 0,
    blue: 0,
};

fn jpeg_output(background: Rgb) -> OutputFormat {
    OutputFormat::Jpeg(JpegOptions {
        quality: 90,
        background,
    })
}

fn outputs() -> [(OutputFormat, Codec); 5] {
    [
        (OutputFormat::Png, Codec::Png),
        (OutputFormat::Tiff, Codec::Tiff),
        (OutputFormat::WebpLossless, Codec::WebP),
        (OutputFormat::WebpLossy(80), Codec::WebP),
        (jpeg_output(RED), Codec::Jpeg),
    ]
}

fn run(
    source: Vec<u8>,
    output: OutputFormat,
    fit_within: Option<(u32, u32)>,
    limits: &ImageLimits,
) -> Result<Transformed, ImageError> {
    transform(
        &MemoryBlob::new(source),
        output,
        fit_within.map(|(width, height)| ImageSize { width, height }),
        limits,
        &whenever,
        &AtomicBool::new(false),
    )
}

/// The pixels of the file, which has to be of `codec` and of the told size.
fn read_back(transformed: &Transformed, codec: Codec) -> RgbaImage {
    assert_eq!(
        image::guess_format(&transformed.bytes).expect("a known format"),
        codec
    );
    let picture = image::load_from_memory(&transformed.bytes)
        .expect("decodes")
        .into_rgba8();
    assert_eq!(
        (picture.width(), picture.height()),
        (transformed.size.width, transformed.size.height)
    );
    picture
}

/// `width` by `height` pixels of one colour as a PNG.
fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    encoded(
        &RgbaImage::from_pixel(width, height, Rgba(color)).into(),
        Codec::Png,
    )
}

/// Lossy encoders move colours a little.
fn close_to(pixel: &Rgba<u8>, color: [u8; 3]) -> bool {
    pixel.0[..3]
        .iter()
        .zip(color)
        .all(|(&channel, wanted)| channel.abs_diff(wanted) < 24)
}

#[test]
fn every_output_reads_back_in_its_format_and_size() {
    for (output, codec) in outputs() {
        let written = run(
            png(8, 6, [0, 128, 0, 255]),
            output,
            None,
            &ImageLimits::DEFAULT,
        )
        .expect("transforms");
        // The two WebP outputs differ in the chunk that holds the pixels.
        match output {
            OutputFormat::WebpLossy(_) => assert_eq!(&written.bytes[12..16], b"VP8 "),
            OutputFormat::WebpLossless => assert_eq!(&written.bytes[12..16], b"VP8L"),
            _ => {}
        }
        let picture = read_back(&written, codec);
        assert_eq!((picture.width(), picture.height()), (8, 6), "{output:?}");
        assert!(close_to(picture.get_pixel(4, 3), [0, 128, 0]), "{output:?}");
    }
}

#[test]
fn a_picture_is_fitted_within_the_bounds_and_never_enlarged() {
    for (source, fit_within, expected) in [
        ((8, 6), (100, 100), (8, 6)),
        ((8, 6), (4, 4), (4, 3)),
        ((6, 8), (4, 4), (3, 4)),
        ((8, 6), (8, 3), (4, 3)),
        ((1, 500), (10, 10), (1, 10)),
        ((500, 1), (10, 10), (10, 1)),
    ] {
        let written = run(
            png(source.0, source.1, [1, 2, 3, 255]),
            OutputFormat::Png,
            Some(fit_within),
            &ImageLimits::DEFAULT,
        )
        .expect("transforms");
        assert_eq!(
            (written.size.width, written.size.height),
            expected,
            "{source:?} within {fit_within:?}"
        );
    }
}

/// Stored 40 by 20, red left and blue right, and shown turned by a quarter:
/// 20 by 40, red above blue.
#[test]
fn a_turned_picture_comes_out_upright_within_the_turned_bounds() {
    let stored = RgbaImage::from_fn(40, 20, |x, _| {
        Rgba(if x < 20 {
            [255, 0, 0, 255]
        } else {
            [0, 0, 255, 255]
        })
    });

    let written = run(
        turned_jpeg(&stored.into()),
        OutputFormat::Png,
        Some((10, 30)),
        &ImageLimits::DEFAULT,
    )
    .expect("transforms");

    let picture = read_back(&written, Codec::Png);
    assert_eq!((picture.width(), picture.height()), (10, 20));
    assert!(close_to(picture.get_pixel(5, 2), [255, 0, 0]));
    assert!(close_to(picture.get_pixel(5, 17), [0, 0, 255]));
}

#[test]
fn transparency_shows_the_background_in_jpeg_and_stays_in_webp() {
    let clear = png(8, 8, [0, 255, 0, 0]);

    let jpeg = run(clear.clone(), jpeg_output(RED), None, &ImageLimits::DEFAULT).expect("a JPEG");
    assert!(close_to(
        read_back(&jpeg, Codec::Jpeg).get_pixel(4, 4),
        [255, 0, 0]
    ));
    for output in [OutputFormat::WebpLossless, OutputFormat::WebpLossy(80)] {
        let webp = run(clear.clone(), output, None, &ImageLimits::DEFAULT).expect("a WebP");
        assert_eq!(
            read_back(&webp, Codec::WebP).get_pixel(4, 4).0[3],
            0,
            "{output:?}"
        );
    }
}

#[test]
fn half_transparent_pixels_are_mixed_with_the_background() {
    let half = png(8, 8, [0, 0, 255, 128]);

    let jpeg = run(half, jpeg_output(RED), None, &ImageLimits::DEFAULT).expect("a JPEG");

    assert!(close_to(
        read_back(&jpeg, Codec::Jpeg).get_pixel(4, 4),
        [127, 0, 128]
    ));
}

#[test]
fn a_lossy_webp_takes_odd_sides() {
    let written = run(
        png(7, 5, [9, 9, 9, 255]),
        OutputFormat::WebpLossy(50),
        None,
        &ImageLimits::DEFAULT,
    )
    .expect("transforms");

    let picture = read_back(&written, Codec::WebP);
    assert_eq!((picture.width(), picture.height()), (7, 5));
}

#[test]
fn each_limit_admits_a_picture_at_it_and_refuses_one_past_it() {
    let source = png(8, 6, [0, 0, 0, 255]);
    let jpeg = encoded(&image::DynamicImage::new_rgb8(8, 6), Codec::Jpeg);
    let file = jpeg.len() as u64;
    let generous = ImageLimits::DEFAULT;
    let cases = [
        (
            &source,
            ImageLimits {
                max_side: 8,
                ..generous
            },
            ImageLimits {
                max_side: 7,
                ..generous
            },
        ),
        (
            &source,
            ImageLimits {
                max_pixels: 48,
                ..generous
            },
            ImageLimits {
                max_pixels: 47,
                ..generous
            },
        ),
        (
            &source,
            ImageLimits {
                max_decoded_bytes: 192,
                ..generous
            },
            ImageLimits {
                max_decoded_bytes: 191,
                ..generous
            },
        ),
        (
            &jpeg,
            ImageLimits {
                max_jpeg_bytes: file,
                ..generous
            },
            ImageLimits {
                max_jpeg_bytes: file - 1,
                ..generous
            },
        ),
    ];
    for (source, at, past) in cases {
        run(source.clone(), OutputFormat::Png, None, &at).expect("within the limit");
        assert_eq!(
            run(source.clone(), OutputFormat::Png, None, &past),
            Err(ImageError::TooLarge),
            "{past:?}"
        );
    }
}

#[test]
fn a_side_past_webps_own_is_too_large_for_webp_only() {
    let wide = png(MAX_WEBP_SIDE + 1, 1, [0, 0, 0, 255]);

    for output in [OutputFormat::WebpLossless, OutputFormat::WebpLossy(80)] {
        assert_eq!(
            run(wide.clone(), output, None, &ImageLimits::DEFAULT),
            Err(ImageError::TooLarge),
            "{output:?}"
        );
    }
    run(wide, OutputFormat::Png, None, &ImageLimits::DEFAULT).expect("a PNG takes it");
}

#[test]
fn a_set_abort_flag_ends_the_work_before_the_first_read() {
    let ended = transform(
        &PanickingBlob,
        OutputFormat::Png,
        None,
        &ImageLimits::DEFAULT,
        &whenever,
        &AtomicBool::new(true),
    );

    assert_eq!(
        ended,
        Err(ImageError::Other("the transformation was ended".to_owned()))
    );
}

#[test]
fn a_panic_and_a_blob_that_is_gone_are_errors() {
    let abort = AtomicBool::new(false);
    let with = |blob: &dyn Blob| {
        transform(
            blob,
            OutputFormat::Png,
            None,
            &ImageLimits::DEFAULT,
            &whenever,
            &abort,
        )
    };

    assert_eq!(
        with(&PanickingBlob),
        Err(ImageError::Other("the decoder failed".to_owned()))
    );
    assert_eq!(
        with(&FailingBlob::gone(png(8, 6, [0; 4]), 16)),
        Err(ImageError::Other(
            "the content can no longer be read".to_owned()
        ))
    );
}

/// The picture `source` holds, written as a PNG and read back.
fn as_png(source: Vec<u8>) -> DynamicImage {
    let written = run(source, OutputFormat::Png, None, &ImageLimits::DEFAULT).expect("transforms");
    image::load_from_memory_with_format(&written.bytes, Codec::Png).expect("a PNG")
}

#[test]
fn each_source_format_is_read() {
    let green: DynamicImage = RgbImage::from_pixel(8, 6, image::Rgb([0, 128, 0])).into();
    for codec in [
        Codec::Png,
        Codec::Jpeg,
        Codec::WebP,
        Codec::Gif,
        Codec::Tiff,
        Codec::Bmp,
    ] {
        let picture = as_png(encoded(&green, codec)).into_rgba8();
        assert_eq!((picture.width(), picture.height()), (8, 6), "{codec:?}");
        assert!(close_to(picture.get_pixel(4, 3), [0, 128, 0]), "{codec:?}");
    }
}

#[test]
fn an_animation_gives_its_first_frame() {
    let picture = as_png(gif(2)).into_rgba8();

    assert_eq!(picture.get_pixel(1, 1).0[..3], [0, 0, 0]);
}

#[test]
fn a_picture_of_16_bits_a_channel_comes_out_with_8() {
    let deep: DynamicImage =
        image::ImageBuffer::from_pixel(2, 2, image::Rgb([u16::MAX, 0, 0])).into();

    let picture = as_png(encoded(&deep, Codec::Png));

    assert_eq!(picture.color(), image::ColorType::Rgb8);
    assert_eq!(picture.into_rgb8().get_pixel(0, 0).0, [255, 0, 0]);
}

/// A cut-out would otherwise get a rim in the colour that its transparent
/// pixels hide.
#[test]
fn scaling_does_not_mix_in_the_colour_of_transparent_pixels() {
    let mut pixels = RgbaImage::new(2, 1);
    pixels.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    pixels.put_pixel(1, 0, Rgba([0, 255, 0, 0]));
    let written = run(
        encoded(&pixels.into(), Codec::Png),
        OutputFormat::Png,
        Some((1, 1)),
        &ImageLimits::DEFAULT,
    )
    .expect("transforms");

    let small = image::load_from_memory_with_format(&written.bytes, Codec::Png).expect("a PNG");

    assert_eq!(small.into_rgba8().get_pixel(0, 0).0[..3], [255, 0, 0]);
}
