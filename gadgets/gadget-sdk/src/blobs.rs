// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Content that is too large for a gadget's memory, such as a long text or a
//! big image. The host keeps the bytes. The gadget gets a [`Blob`], a handle
//! that stands for them, and reads only the parts it needs.
//!
//! [`Blob::reader`] reads a blob like a file. It takes one piece at a time
//! from the host, so you decide how much of the content you keep:
//!
//! ```
//! use std::io::Read;
//! use torchsnap_gadget_sdk::blobs::Blob;
//!
//! /// The content as a text, unless it is too long to hold in memory.
//! fn short_text_of(blob: &Blob) -> std::io::Result<Option<String>> {
//!     if blob.size_bytes() > 1024 * 1024 {
//!         return Ok(None);
//!     }
//!     let mut text = String::new();
//!     blob.reader().read_to_string(&mut text)?;
//!     Ok(Some(text))
//! }
//! ```

use std::io::{self, BufRead, Read, Seek, SeekFrom};

use crate::torchsnap::host::blobs as wit;

wit_error! {
    mirrors wit::BlobError;
    /// Why a read of a blob failed.
    ///
    /// A later host may name another reason, so a gadget's `match` needs an
    /// arm for the rest.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum BlobError {
        /// The content can no longer be read.
        Gone => "the content can no longer be read",
        /// The read asked for more bytes than one read may give. The number
        /// is that limit.
        TooLarge(limit: u64) => "more than the limit of {limit} bytes",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// A handle to content the host keeps. Dropping it lets the host free what
/// it held.
pub struct Blob {
    pub(crate) inner: crate::imports::blobs::Blob,
}

impl Blob {
    /// Makes a blob from `bytes`. Use it for small content, as two limits
    /// apply, and the host stops a gadget that goes past one:
    ///
    /// - The bytes count against the gadget's memory until the blob is
    ///   dropped.
    /// - `bytes` may be at most 48 MiB, as for all data a gadget hands the
    ///   host in one call.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            inner: crate::imports::blobs::Blob::new(bytes),
        }
    }

    /// The length of the content in bytes.
    pub fn size_bytes(&self) -> u64 {
        self.inner.size_bytes()
    }

    /// Up to `max_bytes` bytes from `offset`. Fewer only at the end of the
    /// content, and none at or past it. A `max_bytes` over 16 MiB fails with
    /// [`BlobError::TooLarge`], which carries that limit.
    ///
    /// A stored blob can't be read while a transaction that SQLite rolled
    /// back is not ended (see [`SqlHandle::execute`]). The read then fails
    /// with [`BlobError::Other`].
    ///
    /// [`SqlHandle::execute`]: crate::sql_storage::SqlHandle::execute
    pub fn read_at(&self, offset: u64, max_bytes: u32) -> Result<Vec<u8>, BlobError> {
        self.inner.read_at(offset, max_bytes).map_err(Into::into)
    }

    /// The content as a [`Read`] and [`Seek`], from its start.
    pub fn reader(&self) -> BlobReader<'_> {
        BlobReader {
            blob: self,
            position: 0,
            ahead: Vec::new(),
            ahead_at: 0,
        }
    }
}

/// How much [`BlobReader`] asks the host for at a time, so that small reads
/// do not each cross to the host.
const READ_AHEAD_BYTES: u32 = 1024 * 1024;

/// Reads a [`Blob`]. A failed read is an [`io::Error`] that holds the
/// [`BlobError`].
pub struct BlobReader<'blob> {
    blob: &'blob Blob,
    position: u64,
    /// The bytes of the last read from the host, which start at `ahead_at`.
    ahead: Vec<u8>,
    ahead_at: u64,
}

impl Read for BlobReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let rest = self.fill_buf()?;
        let count = rest.len().min(out.len());
        out[..count].copy_from_slice(&rest[..count]);
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for BlobReader<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let buffered = self
            .position
            .checked_sub(self.ahead_at)
            .and_then(|skip| usize::try_from(skip).ok())
            .filter(|&skip| skip < self.ahead.len());
        let skip = match buffered {
            Some(skip) => skip,
            None => {
                self.ahead = self
                    .blob
                    .read_at(self.position, READ_AHEAD_BYTES)
                    .map_err(io::Error::other)?;
                self.ahead_at = self.position;
                0
            }
        };
        Ok(&self.ahead[skip..])
    }

    fn consume(&mut self, amount: usize) {
        self.position += amount as u64;
    }
}

impl Seek for BlobReader<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.blob.size_bytes().checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = position.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid seek to a negative or overflowing position",
            )
        })?;
        Ok(self.position)
    }
}

#[cfg(test)]
#[path = "blobs_tests.rs"]
mod tests;
