// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turns a copy into an entry of the history.

use std::io::{self, Read};

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::describe::{ClipFormat, Excerpt, MAX_INDEX_CHARS, describe};
use crate::history::{self, NewEntry};

/// The most bytes of a text or of markup that are read to describe it. A
/// character has at most four bytes, so this is enough for all the text the
/// index takes. Tags count too, so the search can miss the end of long
/// markup.
const MAX_DESCRIBED_BYTES: u64 = 4 * MAX_INDEX_CHARS as u64;

/// The bytes a PNG's size is read from.
const PNG_HEADER_BYTES: u64 = 24;

/// Records the copy that holds `contents`. One that the history holds
/// already moves to the front.
pub fn record(
    db: &SqlHandle,
    contents: &[(ClipFormat, Blob)],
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

/// The blake3 hash in hex of the formats, sorted by name so that their order
/// does not count. The length goes before each name and each content, so that
/// two different copies never hash the same bytes.
fn content_id(contents: &[(ClipFormat, Blob)]) -> io::Result<String> {
    let mut sorted: Vec<&(ClipFormat, Blob)> = contents.iter().collect();
    sorted.sort_by_key(|(format, _)| format.name());

    let mut hasher = blake3::Hasher::new();
    for (format, content) in sorted {
        let name = format.name().as_bytes();
        hasher.update(&(name.len() as u32).to_le_bytes());
        hasher.update(name);
        hasher.update(&content.size_bytes().to_le_bytes());
        io::copy(&mut content.reader(), &mut hasher)?;
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Reads of each format what its description needs.
fn excerpt(contents: &[(ClipFormat, Blob)]) -> io::Result<Excerpt> {
    let mut excerpt = Excerpt::default();
    for (format, content) in contents {
        let limit = match format {
            ClipFormat::Text | ClipFormat::Html | ClipFormat::Rtf => MAX_DESCRIBED_BYTES,
            // A list cut in the middle would end in a wrong path.
            ClipFormat::Files => content.size_bytes(),
            ClipFormat::Image => PNG_HEADER_BYTES,
        };
        let mut start = Vec::new();
        content.reader().take(limit).read_to_end(&mut start)?;
        let text = || String::from_utf8_lossy(&start).into_owned();

        match format {
            ClipFormat::Text => excerpt.text = Some(text()),
            ClipFormat::Html => excerpt.html = Some(text()),
            ClipFormat::Rtf => excerpt.rtf = Some(text()),
            // The paths of a list are separated by NUL bytes.
            ClipFormat::Files => {
                excerpt.files = Some(text().split('\0').map(str::to_owned).collect())
            }
            ClipFormat::Image => excerpt.image = Some(start),
        }
    }
    Ok(excerpt)
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
