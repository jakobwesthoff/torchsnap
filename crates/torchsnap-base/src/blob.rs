// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Content that a gadget handles without holding it: the host keeps the
//! bytes, or knows where they are, and the gadget holds a handle. Whatever
//! hands a gadget such content implements [`Blob`], and whatever takes it
//! from a gadget reads it through the same trait.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// Bytes a gadget handles without holding them.
pub trait Blob: Send + Sync {
    /// The length of the content.
    fn size_bytes(&self) -> u64;

    /// The host memory this blob keeps alive, 0 for one that reads its
    /// bytes from elsewhere. The host bounds what a gadget's handles keep.
    fn held_bytes(&self) -> u64;

    /// Up to `max_bytes` from `offset`: fewer only at the end of the
    /// content, none at or past it.
    fn read_at(
        &self,
        offset: u64,
        max_bytes: usize,
        bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError>;
}

/// How long a read may go on. A blob that waits for its bytes ends the
/// wait with [`BlobError::Stopped`] at the deadline or once `abort` is set.
pub struct ReadBounds {
    pub deadline: Instant,
    pub abort: Option<Arc<AtomicBool>>,
}

/// Why a read gave no bytes.
#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    /// The bytes can no longer be read.
    #[error("the content can no longer be read")]
    Gone,
    /// The read did not end within its bounds. Trying again can help.
    #[error("the read was stopped")]
    Stopped,
    #[error("{0}")]
    Failed(String),
}

/// A blob whose bytes are in memory. Its reads never wait.
pub struct MemoryBlob {
    bytes: Vec<u8>,
}

impl MemoryBlob {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}

impl Blob for MemoryBlob {
    fn size_bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn held_bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(
        &self,
        offset: u64,
        max_bytes: usize,
        _bounds: &ReadBounds,
    ) -> Result<Vec<u8>, BlobError> {
        let length = self.bytes.len();
        let start = usize::try_from(offset).unwrap_or(length).min(length);
        let end = start.saturating_add(max_bytes).min(length);
        Ok(self.bytes[start..end].to_vec())
    }
}

/// Reads a [`Blob`] as a stream that can seek, for a parser that takes one.
///
/// A parser reports a failed read in its own words, so the reader also keeps
/// the first [`BlobError`] in `failure`, where the caller finds why.
pub struct BlobReader<'a> {
    blob: &'a dyn Blob,
    /// The bounds of one read, asked for each.
    bounds: &'a dyn Fn() -> ReadBounds,
    failure: &'a OnceLock<BlobError>,
    position: u64,
    /// Where the content ends for this reader.
    end: u64,
}

impl<'a> BlobReader<'a> {
    pub fn new(
        blob: &'a dyn Blob,
        bounds: &'a dyn Fn() -> ReadBounds,
        failure: &'a OnceLock<BlobError>,
    ) -> Self {
        Self {
            blob,
            bounds,
            failure,
            position: 0,
            end: blob.size_bytes(),
        }
    }

    /// Lets the content end after `end` bytes, for a parser that would read
    /// all of it and needs only its start.
    #[must_use]
    pub fn ending_at(mut self, end: u64) -> Self {
        self.end = self.end.min(end);
        self
    }
}

impl Read for BlobReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_sub(self.position);
        let wanted = usize::try_from(left)
            .unwrap_or(usize::MAX)
            .min(buffer.len())
            .min(PIECE_BYTES);
        if wanted == 0 {
            return Ok(0);
        }
        match self.blob.read_at(self.position, wanted, &(self.bounds)()) {
            Ok(piece) => {
                buffer[..piece.len()].copy_from_slice(&piece);
                self.position += piece.len() as u64;
                Ok(piece.len())
            }
            Err(error) => {
                let message = error.to_string();
                crate::best_effort::discard(
                    self.failure.set(error),
                    "the first failure is the cause, and a later one only follows it",
                );
                Err(io::Error::other(message))
            }
        }
    }
}

impl Seek for BlobReader<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(offset) => self.end.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = position.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a seek before the start")
        })?;
        Ok(self.position)
    }
}

/// The piece [`read_all`] asks for at a time.
const PIECE_BYTES: usize = 1024 * 1024;

/// The whole content of `blob`, read in pieces. The caller has to bound
/// what it asks this of: the content is in memory afterwards.
pub fn read_all(blob: &dyn Blob, bounds: &ReadBounds) -> Result<Vec<u8>, BlobError> {
    let size = blob.size_bytes();
    // Reserved at once, so that a large content is not copied each time the
    // vector grows.
    let mut content = Vec::with_capacity(size as usize);
    while (content.len() as u64) < size {
        let piece = blob.read_at(content.len() as u64, PIECE_BYTES, bounds)?;
        // Asking again would not end.
        if piece.is_empty() {
            return Err(BlobError::Failed(
                "the content ends before its size".to_owned(),
            ));
        }
        content.extend_from_slice(&piece);
    }
    Ok(content)
}

#[cfg(test)]
#[path = "blob_tests.rs"]
mod tests;
