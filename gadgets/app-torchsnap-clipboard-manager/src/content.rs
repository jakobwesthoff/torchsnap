// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far the history reads into a text or markup that was copied.

use std::io;

use torchsnap_gadget_sdk::blobs::Blob;

use crate::describe::MAX_INDEX_CHARS;

/// The most bytes of a text or of markup that are read. A character has at
/// most four bytes, so this holds as many characters as the index takes.
/// The detail shows at most as many characters, so it reads the same start.
/// Tags and runs of separators count here though the index text drops them,
/// so the search can miss the end of long markup or of deeply indented text.
const MAX_TEXT_BYTES: u32 = 4 * MAX_INDEX_CHARS as u32;

/// The start of a text or of markup, as far as the history looks into it.
pub fn read_text_start(content: &Blob) -> io::Result<String> {
    // Unlike a reader of the blob this fetches no more than asked from the
    // host.
    let start = content
        .read_at(0, MAX_TEXT_BYTES)
        .map_err(io::Error::other)?;
    Ok(String::from_utf8_lossy(&start).into_owned())
}
