// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The picture files and blobs the tests of `info` and `transform` read.

use std::io::Cursor;
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat};
use torchsnap_base::blob::{Blob, BlobError, ReadBounds};

pub fn whenever() -> ReadBounds {
    ReadBounds {
        deadline: Instant::now() + Duration::from_secs(10),
        abort: None,
    }
}

pub fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut file = Cursor::new(Vec::new());
    picture.write_to(&mut file, format).expect("encodes");
    file.into_inner()
}

/// A JPEG whose Exif note says to show it turned a quarter clockwise.
pub fn turned_jpeg(picture: &DynamicImage) -> Vec<u8> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 100)
        .encode_image(&picture.to_rgb8())
        .expect("encodes");
    // An APP1 segment with one TIFF directory of one entry: the tag
    // Orientation (0x0112), a short, one of it, the value 6.
    let exif: &[u8] = &[
        0xff, 0xe1, 0x00, 0x22, b'E', b'x', b'i', b'f', 0, 0, b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1,
        0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0,
    ];
    // Right after the two bytes that start the file.
    jpeg.splice(2..2, exif.iter().copied());
    jpeg
}

/// A GIF of 3 by 2 pixels with `frames` frames, black ones and white ones in
/// turn, from black on.
pub fn gif(frames: usize) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder =
        gif::Encoder::new(&mut file, 3, 2, &[0, 0, 0, 255, 255, 255]).expect("writes the header");
    for index in 0..frames {
        let frame = gif::Frame::from_indexed_pixels(3, 2, vec![(index % 2) as u8; 6], None);
        encoder.write_frame(&frame).expect("writes a frame");
    }
    drop(encoder);
    file
}

/// An animated PNG of two frames.
pub fn apng() -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 3, 2);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_animated(2, 0).expect("two frames");
    let mut writer = encoder.write_header().expect("writes the header");
    for _ in 0..2 {
        writer.write_image_data(&[0; 6]).expect("writes a frame");
    }
    writer.finish().expect("ends the file");
    file
}

/// A PNG of 3 by 2 pixels with a colour profile of `bytes` bytes that do not
/// compress, so the file holds about as many.
pub fn png_with_profile(bytes: usize) -> Vec<u8> {
    let mut info = png::Info::with_size(3, 2);
    info.color_type = png::ColorType::Rgb;
    // Xorshift, as noise does not compress.
    let mut state = 0x9e37_79b9_u32;
    let profile: Vec<u8> = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    })
    .take(bytes)
    .collect();
    info.icc_profile = Some(profile.into());
    let mut file = Vec::new();
    let mut writer = png::Encoder::with_info(&mut file, info)
        .expect("a valid header")
        .write_header()
        .expect("writes the header");
    writer
        .write_image_data(&[0; 18])
        .expect("writes the pixels");
    writer.finish().expect("ends the file");
    file
}

/// A blob whose read panics, which stands for a decoder that panics on what
/// it reads.
pub struct PanickingBlob;

impl Blob for PanickingBlob {
    fn size_bytes(&self) -> u64 {
        64
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, _: u64, _: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        panic!("a decoder gave up")
    }
}

/// A blob whose reads fail from byte `fails_from` on.
pub struct FailingBlob {
    bytes: Vec<u8>,
    fails_from: u64,
    error: fn() -> BlobError,
}

impl FailingBlob {
    pub fn stopped(bytes: Vec<u8>, fails_from: u64) -> Self {
        Self {
            bytes,
            fails_from,
            error: || BlobError::Stopped,
        }
    }

    pub fn gone(bytes: Vec<u8>, fails_from: u64) -> Self {
        Self {
            bytes,
            fails_from,
            error: || BlobError::Gone,
        }
    }
}

impl Blob for FailingBlob {
    fn size_bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn held_bytes(&self) -> u64 {
        0
    }

    fn read_at(&self, offset: u64, max_bytes: usize, _: &ReadBounds) -> Result<Vec<u8>, BlobError> {
        if offset >= self.fails_from {
            return Err((self.error)());
        }
        let start = offset as usize;
        // Never past the failing byte, so that the next read starts there.
        let end = (self.fails_from as usize)
            .min(start.saturating_add(max_bytes))
            .min(self.bytes.len());
        Ok(self.bytes[start..end].to_vec())
    }
}
