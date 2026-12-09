// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bytes on a helper's stdin and stdout: the magic that starts the
//! helper's output, length-prefixed frames, their postcard payloads, and
//! the raw payload section after each request and answer frame.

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
    /// Refused from the length alone, before any of it is read.
    #[error("a payload of {length} bytes, over the limit of {limit}")]
    PayloadTooLarge { length: u64, limit: u64 },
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

/// The bytes a payload section moves at a time, on both sides.
pub(crate) const PAYLOAD_PIECE: usize = 64 * 1024;

/// Why a payload section could not be written.
#[derive(Debug)]
pub(crate) enum PayloadError {
    /// The payload's reader failed or ended before the announced length.
    Read(io::Error),
    /// The other side's pipe took no more.
    Write(io::Error),
}

/// Writes a payload section: the `u64` length, little-endian, then exactly
/// `length` bytes copied from `payload`. The caller flushes.
pub(crate) fn write_payload(
    writer: &mut impl Write,
    payload: &mut dyn Read,
    length: u64,
) -> Result<(), PayloadError> {
    writer
        .write_all(&length.to_le_bytes())
        .map_err(PayloadError::Write)?;
    let mut piece = vec![0u8; PAYLOAD_PIECE];
    let mut left = length;
    while left > 0 {
        let want = usize::try_from(left).map_or(PAYLOAD_PIECE, |left| left.min(PAYLOAD_PIECE));
        let read = match payload.read(&mut piece[..want]) {
            Ok(0) => {
                return Err(PayloadError::Read(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!(
                        "the payload ended after {} of {length} bytes",
                        length - left
                    ),
                )));
            }
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(PayloadError::Read(error)),
        };
        writer
            .write_all(&piece[..read])
            .map_err(PayloadError::Write)?;
        left -= read as u64;
    }
    Ok(())
}

/// What a reader thread hands on, in the order of the stream: a frame,
/// then its payload in pieces, so neither side holds a whole payload in
/// the thread's channel.
#[derive(Debug)]
pub(crate) enum Incoming {
    /// A frame and the length of the payload section after it, 0 for the
    /// `Hello`, which has none.
    Frame(Vec<u8>, u64),
    /// The next piece of that payload, at most [`PAYLOAD_PIECE`] bytes. A
    /// payload's pieces all come before the next frame.
    Piece(Vec<u8>),
}

/// Reads one frame and its payload section and hands them to `send` as
/// they arrive. `Ok(false)` once `send` refuses, as when the receiving
/// side is gone. A length over `max_frame` or `max_payload` is refused
/// before any of it is read.
pub(crate) fn forward_frame_and_payload(
    reader: &mut impl Read,
    max_frame: u32,
    max_payload: u64,
    send: &mut dyn FnMut(Incoming) -> bool,
) -> Result<bool, ReadError> {
    let frame = read_frame(reader, max_frame)?;
    let length = read_payload_length(reader, max_payload)?;
    if !send(Incoming::Frame(frame, length)) {
        return Ok(false);
    }
    let mut left = length;
    while left > 0 {
        let piece = read_payload_piece(reader, left)?;
        left -= piece.len() as u64;
        if !send(Incoming::Piece(piece)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Reads the length of the payload section that follows a frame. A length
/// over `limit` is refused before any of the payload is read.
fn read_payload_length(reader: &mut impl Read, limit: u64) -> Result<u64, ReadError> {
    let mut length = [0u8; 8];
    if fill(reader, &mut length)? < length.len() {
        return Err(ReadError::Truncated);
    }
    let length = u64::from_le_bytes(length);
    if length > limit {
        return Err(ReadError::PayloadTooLarge { length, limit });
    }
    Ok(length)
}

/// Reads the next piece of a payload of which `left` bytes remain: at most
/// [`PAYLOAD_PIECE`] bytes, all of them there.
fn read_payload_piece(reader: &mut impl Read, left: u64) -> Result<Vec<u8>, ReadError> {
    let size = usize::try_from(left).map_or(PAYLOAD_PIECE, |left| left.min(PAYLOAD_PIECE));
    let mut piece = vec![0u8; size];
    if fill(reader, &mut piece)? < size {
        return Err(ReadError::Truncated);
    }
    Ok(piece)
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
