// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bytes of a word list as a stream of its text.
//!
//! The user hands over the plain `de-en.txt` or its gzip archive. The
//! stream looks at the first two bytes to tell them apart, so a renamed
//! file still works. A gzip stream is decoded as it is read, and the text
//! it yields is capped, so a small archive that expands into gigabytes
//! ends as an error instead of filling the memory of the gadget.

use std::fmt;
use std::io::{self, Cursor, Read};

use flate2::read::MultiGzDecoder;

/// The most text a word list may have. The real list is 28 MB.
pub const MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;

/// The text went past the cap.
#[derive(Debug)]
pub struct TooLarge {
    pub limit: u64,
}

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the text is longer than {} bytes", self.limit)
    }
}

impl std::error::Error for TooLarge {}

/// Whether a read failed because the text went past the cap.
pub fn is_too_large(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.downcast_ref::<TooLarge>().is_some())
}

/// Passes at most `remaining` bytes and fails on the byte after them.
struct Capped<R> {
    inner: R,
    limit: u64,
    remaining: u64,
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        // One byte more than the room left is read, so an over-long text
        // shows itself even when it is exactly one byte over.
        let wanted = buffer
            .len()
            .min(usize::try_from(self.remaining + 1).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buffer[..wanted])?;
        if read as u64 > self.remaining {
            return Err(io::Error::other(TooLarge { limit: self.limit }));
        }
        self.remaining -= read as u64;
        Ok(read)
    }
}

/// The text of `bytes`, which are plain text or gzip, capped at
/// [`MAX_TEXT_BYTES`].
pub fn open(bytes: Vec<u8>) -> Box<dyn Read> {
    open_capped(bytes, MAX_TEXT_BYTES)
}

/// Like [`open`] with a cap of `limit` bytes.
pub fn open_capped(bytes: Vec<u8>, limit: u64) -> Box<dyn Read> {
    const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
    let compressed = bytes.starts_with(&GZIP_MAGIC);
    let cursor = Cursor::new(bytes);
    let inner: Box<dyn Read> = if compressed {
        Box::new(MultiGzDecoder::new(cursor))
    } else {
        Box::new(cursor)
    };
    Box::new(Capped {
        inner,
        limit,
        remaining: limit,
    })
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
