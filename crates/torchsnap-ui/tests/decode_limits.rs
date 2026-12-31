// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A picture that declares huge dimensions is refused before the decoder
//! allocates for it. The test binary counts the largest single allocation
//! through its own global allocator, so the claim is measured, not inferred
//! from the result. It is a binary of its own because a global allocator
//! is process-wide.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::ImageFormat;
use torchsnap_ui::image::{DecodeRefusal, Fit, MAX_DECODE_BYTES, decode_box, decode_square};

/// The system allocator, recording the largest allocation it served.
struct Measuring;

static LARGEST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed on to `System` unchanged; the wrapper only
// records the requested size.
unsafe impl GlobalAlloc for Measuring {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::SeqCst);
        // SAFETY: the caller's contract for `layout` is passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        LARGEST.fetch_max(new_size, Ordering::SeqCst);
        // SAFETY: `ptr` came from `System` with `layout`, as the caller
        // guarantees.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Measuring = Measuring;

/// The tests of this binary share `LARGEST`, so they take turns.
static SERIAL: Mutex<()> = Mutex::new(());

/// A small PNG whose header declares `width` by `height` pixels. Only the
/// header is rewritten; the pixel data stays that of a 4 by 4 picture.
fn png_declaring(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    // Signature (8 bytes), then the IHDR chunk: length (4), type (4),
    // width (4), height (4), five more bytes of data, CRC (4).
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&bytes[12..29]);
    bytes[29..33].copy_from_slice(&crc.to_be_bytes());
    bytes
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn a_20_kb_png_declaring_30_000_square_pixels_is_refused_before_allocation() {
    let _turn = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = png_declaring(30_000, 30_000);
    assert!(bytes.len() < 20 * 1024);

    LARGEST.store(0, Ordering::SeqCst);
    let refusal = decode_box(ImageFormat::Png, &bytes, (256, 256), Fit::Contain).err();
    let icon = decode_square(ImageFormat::Png, &bytes, 36);
    let largest = LARGEST.load(Ordering::SeqCst);

    assert_eq!(refusal, Some(DecodeRefusal::TooLarge));
    assert!(icon.is_none());
    assert!(
        (largest as u64) < MAX_DECODE_BYTES,
        "the largest allocation was {largest} bytes"
    );
}

/// A real PNG of `side` square pixels in RGBA, encoded before the
/// measurement starts. Stored without compression or filters: the decoder
/// allocates by the dimensions, and compressing 64 MiB of pixels in a test
/// build costs more than all the decoding the test measures.
fn png_of_side(side: u32) -> Vec<u8> {
    use image::ImageEncoder as _;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};

    let picture = image::RgbaImage::from_fn(side, side, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255])
    });
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(
        &mut bytes,
        CompressionType::Uncompressed,
        FilterType::NoFilter,
    )
    .write_image(
        picture.as_raw(),
        side,
        side,
        image::ExtendedColorType::Rgba8,
    )
    .expect("encoding to memory cannot fail");
    bytes
}

/// A picture at [`MAX_DECODE_SIDE`](torchsnap_ui::image::MAX_DECODE_SIDE),
/// the limit of every format but PNG, decodes into a box without any single
/// allocation above the decode bound: the decoded frame itself is the
/// largest, and scaling it into the box adds none larger. A large
/// downscale (Cover into 1600) and one of a few percent (Contain into 4096
/// by 4000) are both measured.
#[test]
fn a_picture_at_the_side_limit_scales_into_a_box_within_the_decode_bound() {
    let _turn = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = png_of_side(4096);

    for (box_px, fit, expected) in [
        ((1600, 1600), Fit::Cover, (1600, 1600)),
        ((4096, 4000), Fit::Contain, (4000, 4000)),
    ] {
        LARGEST.store(0, Ordering::SeqCst);
        let image = decode_box(ImageFormat::Png, &bytes, box_px, fit).expect("the picture decodes");
        let largest = LARGEST.load(Ordering::SeqCst);

        let size = image.size(0);
        assert_eq!(
            (size.width.0, size.height.0),
            expected,
            "{fit:?} into {box_px:?}"
        );
        assert!(
            (largest as u64) <= MAX_DECODE_BYTES,
            "{fit:?} into {box_px:?}: the largest allocation was {largest} bytes"
        );
    }
}

#[test]
fn a_png_of_11_000_square_pixels_never_reaches_a_large_allocation() {
    let _turn = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // The `image` crate's default limits let the decoder allocate the
    // buffer for this size: 484 MB of RGBA fit its 512 MiB cap.
    let bytes = png_declaring(11_000, 11_000);

    LARGEST.store(0, Ordering::SeqCst);
    let refusal = decode_box(ImageFormat::Png, &bytes, (256, 256), Fit::Contain).err();
    let largest = LARGEST.load(Ordering::SeqCst);

    assert_eq!(refusal, Some(DecodeRefusal::TooLarge));
    assert!(
        (largest as u64) < MAX_DECODE_BYTES,
        "the largest allocation was {largest} bytes"
    );
}

/// A grey picture is scaled as grey and only the small result becomes RGBA,
/// which for the whole 6000 by 6000 pixels would take 137 MiB.
#[test]
fn a_large_grey_png_is_scaled_before_it_becomes_rgba() {
    let _turn = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut bytes = Vec::new();
    image::DynamicImage::new_luma8(6000, 6000)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");

    LARGEST.store(0, Ordering::SeqCst);
    let image = decode_box(ImageFormat::Png, &bytes, (256, 256), Fit::Contain)
        .expect("the picture decodes");
    let largest = LARGEST.load(Ordering::SeqCst);

    assert_eq!(image.size(0).width.0, 256);
    assert!(
        (largest as u64) <= MAX_DECODE_BYTES,
        "the largest allocation was {largest} bytes"
    );
}
