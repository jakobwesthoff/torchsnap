// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turns a copy into an entry of the history.

use std::io::{self, Read};

use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::describe::{Excerpt, MAX_INDEX_CHARS, describe};
use crate::history::{self, NewEntry, format_name};

/// The most bytes of a text or of markup that are read to describe it. A
/// character has at most four bytes, so this holds as many characters as the
/// index takes. Tags and runs of separators count here though the index text
/// drops them, so the search can miss the end of long markup or of deeply
/// indented text.
const MAX_DESCRIBED_BYTES: u64 = 4 * MAX_INDEX_CHARS as u64;

/// The bytes a PNG's size is read from.
const PNG_HEADER_BYTES: u64 = 24;

/// The hex digits of an id.
const ID_CHARS: usize = 32;

/// Records the copy that holds `contents`. One that the history holds
/// already moves to the front.
pub fn record(
    db: &SqlHandle,
    contents: &[ClipItem],
    source_app: Option<&str>,
    now: i64,
) -> Result<(), String> {
    let unreadable = |error: io::Error| format!("read the copy: {error}");

    let id = content_id(contents).map_err(unreadable)?;
    if history::copied_again(db, &id, now, source_app)? {
        return Ok(());
    }

    let description = describe(&excerpt(contents).map_err(unreadable)?);
    history::insert(
        db,
        &NewEntry {
            id: &id,
            copied_at: now,
            source_app,
            description: &description,
        },
        contents,
    )
}

/// The first 128 bits of the blake3 hash of the formats in hex, which no two
/// copies share by chance. The formats are sorted by name so that their order
/// does not count. The length goes before each name and each content, so that
/// two different copies never hash the same bytes.
fn content_id(contents: &[ClipItem]) -> io::Result<String> {
    let mut sorted: Vec<&ClipItem> = contents.iter().collect();
    sorted.sort_by_key(|item| format_name(item.format()));

    let mut hasher = blake3::Hasher::new();
    for item in sorted {
        let content = item.content();
        let name = format_name(item.format()).as_bytes();
        hasher.update(&(name.len() as u32).to_le_bytes());
        hasher.update(name);
        hasher.update(&content.size_bytes().to_le_bytes());
        io::copy(&mut content.reader(), &mut hasher)?;
    }
    Ok(hasher.finalize().to_hex()[..ID_CHARS].to_owned())
}

/// Reads of each format what its description needs.
fn excerpt(contents: &[ClipItem]) -> io::Result<Excerpt> {
    let mut excerpt = Excerpt::default();
    for item in contents {
        // A list cut in the middle would end in a wrong path, so it is read
        // as a whole.
        if item.format() == ClipFormat::Files {
            excerpt.files = Some(item.read_paths().map_err(io::Error::other)?);
            continue;
        }
        let limit = match item.format() {
            ClipFormat::Image => PNG_HEADER_BYTES,
            _ => MAX_DESCRIBED_BYTES,
        };
        let mut start = Vec::new();
        item.content()
            .reader()
            .take(limit)
            .read_to_end(&mut start)?;
        let text = || String::from_utf8_lossy(&start).into_owned();

        match item.format() {
            ClipFormat::Text => excerpt.text = Some(text()),
            ClipFormat::Html => excerpt.html = Some(text()),
            ClipFormat::Rtf => excerpt.rtf = Some(text()),
            ClipFormat::Image => excerpt.image = Some(start),
            ClipFormat::Files => unreachable!("read above"),
        }
    }
    Ok(excerpt)
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
