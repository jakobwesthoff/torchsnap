// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bytes on a helper's stdin and stdout: the magic that starts the
//! helper's output, length-prefixed frames, and their postcard payloads.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use super::{Failure, Helper};

/// What a helper writes before its first frame. `0xF5` never occurs in
/// UTF-8, so no line of text printed before it can contain the sequence.
pub(crate) const MAGIC: [u8; 8] = [0xF5, b'T', b'S', b'N', b'P', b'H', b'L', b'P'];

/// How much other output may come before [`MAGIC`]. A re-executed test
/// binary prints libtest's own lines first, a few dozen bytes.
pub(crate) const MAX_TEXT_BEFORE_MAGIC: usize = 4096;

/// Why a stream of frames ended or could not be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    /// The stream ended where a frame or the magic would start.
    #[error("the stream ended")]
    Ended,
    #[error("the stream ended inside a frame")]
    Truncated,
    #[error("a frame of zero bytes")]
    Empty,
    /// Refused from the length alone, before any of it is allocated.
    #[error("a frame of {length} bytes, over the limit of {limit}")]
    TooLarge { length: u32, limit: u32 },
    #[error("no handshake within the first {MAX_TEXT_BEFORE_MAGIC} bytes of output")]
    NoMagic,
    #[error("read the stream")]
    Io(#[source] io::Error),
}

/// Reads up to and including [`MAGIC`], skipping at most
/// [`MAX_TEXT_BEFORE_MAGIC`] bytes of other output before it.
pub(crate) fn skip_to_magic(reader: &mut impl Read) -> Result<(), ReadError> {
    let mut window = [0u8; MAGIC.len()];
    for seen in 1..=MAX_TEXT_BEFORE_MAGIC + MAGIC.len() {
        let mut byte = [0u8; 1];
        match reader.read_exact(&mut byte) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(ReadError::Ended);
            }
            Err(error) => return Err(ReadError::Io(error)),
        }
        window.rotate_left(1);
        window[MAGIC.len() - 1] = byte[0];
        if seen >= MAGIC.len() && window == MAGIC {
            return Ok(());
        }
    }
    Err(ReadError::NoMagic)
}

/// Reads one frame's payload. A length over `limit` is refused before
/// anything is allocated, as the other side's frames are untrusted.
pub(crate) fn read_frame(reader: &mut impl Read, limit: u32) -> Result<Vec<u8>, ReadError> {
    let mut length = [0u8; 4];
    match fill(reader, &mut length)? {
        0 => return Err(ReadError::Ended),
        4 => {}
        _ => return Err(ReadError::Truncated),
    }
    let length = u32::from_le_bytes(length);
    if length == 0 {
        return Err(ReadError::Empty);
    }
    if length > limit {
        return Err(ReadError::TooLarge { length, limit });
    }
    // The buffer grows with what arrives, so a frame announced near the
    // limit and then cut short holds only the bytes that came.
    let mut payload = Vec::new();
    reader
        .take(u64::from(length))
        .read_to_end(&mut payload)
        .map_err(ReadError::Io)?;
    if payload.len() < length as usize {
        return Err(ReadError::Truncated);
    }
    Ok(payload)
}

/// Reads into `buffer` until it is full or the stream ends, and returns
/// how many bytes it holds.
fn fill(reader: &mut impl Read, buffer: &mut [u8]) -> Result<usize, ReadError> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(ReadError::Io(error)),
        }
    }
    Ok(filled)
}

/// Writes one frame. The caller flushes.
pub(crate) fn write_frame(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(payload)
}

/// A frame as it is read. The variants keep their order for every
/// protocol version: `Hello` is variant 0 with `protocol` first, so an
/// app can read the protocol of any helper.
#[derive(Deserialize)]
#[serde(bound = "")]
pub(crate) enum Frame<H: Helper> {
    Hello {
        #[expect(
            dead_code,
            reason = "`check_hello` reads the protocol before the frame is decoded; the field keeps the layout"
        )]
        protocol: u32,
        identity: H::Identity,
    },
    Request(H::Request),
    Answer(Result<H::Answer, Failure>),
}

/// A frame as it is written, from borrowed values. It has the variants of
/// [`Frame`] in the same order, so postcard writes the same bytes.
#[derive(Serialize)]
#[serde(bound = "")]
pub(crate) enum FrameRef<'a, H: Helper> {
    Hello {
        protocol: u32,
        identity: &'a H::Identity,
    },
    Request(&'a H::Request),
    Answer(&'a Result<H::Answer, Failure>),
}

pub(crate) fn encode<H: Helper>(frame: &FrameRef<'_, H>) -> postcard::Result<Vec<u8>> {
    postcard::to_stdvec(frame)
}

pub(crate) fn decode<H: Helper>(payload: &[u8]) -> postcard::Result<Frame<H>> {
    postcard::from_bytes(payload)
}

/// What a handshake that does not match carries: the helper's protocol,
/// when it could be read, and its identity or why it could not be read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Mismatch {
    pub(crate) protocol: Option<u32>,
    pub(crate) identity: String,
}

/// Checks the first frame of a helper of kind `H` against the identity
/// this app expects.
pub(crate) fn check_hello<H: Helper>(payload: &[u8], expect: &H::Identity) -> Result<(), Mismatch> {
    // Postcard writes the variant index and then `protocol`, both as
    // varints, which this pair reads whatever follows them.
    let (variant, protocol) = match postcard::take_from_bytes::<(u32, u32)>(payload) {
        Ok(((variant, protocol), _)) => (variant, protocol),
        Err(error) => {
            return Err(Mismatch {
                protocol: None,
                identity: format!("unreadable handshake: {error}"),
            });
        }
    };
    if variant != 0 {
        return Err(Mismatch {
            protocol: None,
            identity: format!("the first frame is not a handshake (variant {variant})"),
        });
    }
    if protocol != H::PROTOCOL {
        return Err(Mismatch {
            protocol: Some(protocol),
            identity: format!("not read, as this app speaks protocol {}", H::PROTOCOL),
        });
    }
    match decode::<H>(payload) {
        Ok(Frame::Hello { identity, .. }) if identity == *expect => Ok(()),
        Ok(Frame::Hello { identity, .. }) => Err(Mismatch {
            protocol: Some(protocol),
            identity: format!("{identity:?}, this app expects {expect:?}"),
        }),
        Ok(_) => unreachable!("variant 0 is Hello"),
        Err(error) => Err(Mismatch {
            protocol: Some(protocol),
            identity: format!("unreadable identity: {error}"),
        }),
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
