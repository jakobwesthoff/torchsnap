// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A file the user picked, as a stream of bytes.
//!
//! The whole-file read of the host stops at 16 MiB, and the plain word
//! list is 28 MB. The host's file reader reads a file in parts, and fixes
//! its size and modification time when it opens, so it keeps reading the
//! file it opened even if the user picks another one meanwhile.

use std::io::{self, Read};

use torchsnap_gadget_sdk::filesystem::{self, FsError};

/// How much one call of the host brings in. The importer reads in parts of
/// 64 KiB, so this keeps the calls to a sixteenth.
const READ_AHEAD: u32 = 1024 * 1024;

pub struct FileSource {
    reader: filesystem::FileReader,
    offset: u64,
    chunk: Vec<u8>,
    used: usize,
}

impl FileSource {
    pub fn open(path: &str) -> Result<Self, FsError> {
        Ok(Self {
            reader: filesystem::open_read(path)?,
            offset: 0,
            chunk: Vec::new(),
            used: 0,
        })
    }

    pub fn size_bytes(&self) -> u64 {
        self.reader.size_bytes()
    }
}

impl Read for FileSource {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.used == self.chunk.len() {
            self.chunk = self
                .reader
                .read_at(self.offset, READ_AHEAD)
                .map_err(io::Error::other)?;
            self.offset += self.chunk.len() as u64;
            self.used = 0;
        }
        let wanted = buffer.len().min(self.chunk.len() - self.used);
        buffer[..wanted].copy_from_slice(&self.chunk[self.used..self.used + wanted]);
        self.used += wanted;
        Ok(wanted)
    }
}

#[cfg(test)]
#[path = "file_source_tests.rs"]
mod tests;
