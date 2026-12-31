// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far the history reads into the content of a copy: the start of a text
//! and the header of a picture.

use std::io;

use torchsnap_gadget_sdk::blobs::Blob;

use crate::describe::MAX_INDEX_CHARS;

/// The most bytes of a text or of markup that are read. A character has at
/// most four bytes, so this holds as many characters as the index takes.
/// The detail shows at most as many characters, so it reads the same start.
/// Tags and runs of separators count here though the index text drops them,
/// so the search can miss the end of long markup or of deeply indented text.
const MAX_TEXT_BYTES: u32 = 4 * MAX_INDEX_CHARS as u32;

/// The bytes a PNG's size is read from.
const PNG_HEADER_BYTES: u32 = 24;

/// The start of a text or of markup, as far as the history looks into it.
pub fn read_text_start(content: &Blob) -> io::Result<String> {
    let start = read_start(content, MAX_TEXT_BYTES)?;
    Ok(String::from_utf8_lossy(&start).into_owned())
}

/// The start of an image, which [`png_dimensions`] reads its size from.
pub fn read_image_header(content: &Blob) -> io::Result<Vec<u8>> {
    read_start(content, PNG_HEADER_BYTES)
}

/// The first `limit` bytes, or all of a shorter content. Unlike a reader of
/// the blob this fetches no more than that from the host.
fn read_start(content: &Blob, limit: u32) -> io::Result<Vec<u8>> {
    content.read_at(0, limit).map_err(io::Error::other)
}

/// Width and height from the IHDR chunk, which every PNG starts with
/// after its signature. `None` for other bytes.
pub fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    let header: &[u8; 24] = png.first_chunk()?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n") || &header[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes(std::array::from_fn(|i| header[at + i]));
    let (width, height) = (side(16), side(20));
    (width > 0 && height > 0).then_some((width, height))
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
