// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turns a copy into an entry of the history.

use std::io;

use torchsnap_gadget_sdk::blobs::{Blob, BlobError};
use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::debug;
use torchsnap_gadget_sdk::images;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::content::read_text_start;
use crate::describe::Kind;
use crate::describe::{Excerpt, Picture, describe};
use crate::history::{self, NewEntry, kind_name, picture_name};

/// The hex digits of an id.
const ID_CHARS: usize = 32;

/// The bytes of two blobs that are compared at a time.
const COMPARED_BYTES: u32 = 1024 * 1024;

/// Records the copy that holds `contents`. One that the history holds
/// already moves to the front. One that is only a part of the newest entry is
/// left out.
///
/// The id is that of the entry whose picture needs a preview: an image entry
/// that has none, with a picture Torchsnap can read.
pub fn record(
    db: &SqlHandle,
    contents: &[ClipItem],
    source_app: Option<&str>,
    now: i64,
) -> Result<Option<String>, String> {
    let unreadable = |error: io::Error| format!("read the copy: {error}");

    let id = content_id(contents).map_err(unreadable)?;
    // Before the move, or an older entry that holds just this part would come
    // to the front.
    if is_part_of_newest(db, &id, contents)? {
        report(
            "Left out the copy: it is a part of the newest entry",
            contents,
            source_app,
        );
        return Ok(None);
    }
    if history::copied_again(db, &id, now, source_app)? {
        report(
            "Moved the copy to the front: the history holds it already",
            contents,
            source_app,
        );
        // A quit or a failure can have left the picture without a preview.
        // The stored preview is asked for first, as `info` reads the picture.
        if let Some(picture) = picture_to_preview(contents)
            && history::stored_preview(db, &id)?.is_none()
            && images::info(picture.content()).is_ok()
        {
            return Ok(Some(id));
        }
        return Ok(None);
    }

    let excerpt = excerpt(contents).map_err(unreadable)?;
    let readable = excerpt.image.as_ref().is_some_and(|it| it.size.is_some());
    let description = describe(&excerpt);
    history::insert(
        db,
        &NewEntry {
            id: &id,
            copied_at: now,
            source_app,
            description: &description,
        },
        contents,
    )?;
    report("Stored the copy", contents, source_app);
    let wanted = readable && description.primary_format == Kind::Image;
    Ok(wanted.then_some(id))
}

/// A record of what came of a copy. It names the formats only: no record
/// holds what was copied.
fn report(outcome: &str, contents: &[ClipItem], source_app: Option<&str>) {
    let formats: Vec<&str> = contents
        .iter()
        .map(|item| kind_name(Kind::of(item.format())))
        .collect();
    debug!(
        formats = formats.join(", "),
        source_app = source_app.unwrap_or("unknown");
        "{outcome}"
    );
}

/// The picture of a copy that makes an image entry. Copied files are a files
/// entry, whatever picture comes with them.
fn picture_to_preview(contents: &[ClipItem]) -> Option<&ClipItem> {
    let files = contents
        .iter()
        .any(|item| *item.format() == ClipFormat::Files);
    contents
        .iter()
        .find(|item| !files && Kind::of(item.format()) == Kind::Image)
}

/// Whether each format of `contents` is one of the newest entry, with the
/// same bytes. `false` when the newest entry has the id `id` of the copy: it
/// is the same copy then and no part of it.
///
/// A desktop can take the clipboard over when the app a copy came from closes,
/// and offer only a part of the copy, as GNOME does.
fn is_part_of_newest(db: &SqlHandle, id: &str, contents: &[ClipItem]) -> Result<bool, String> {
    let Some(newest) = history::newest_id(db)? else {
        return Ok(false);
    };
    if newest == id {
        return Ok(false);
    }
    let Some(entry) = history::entry(db, &newest)? else {
        return Ok(false);
    };
    // The sizes are known without reading, so they are compared first.
    let same_sizes = contents.iter().all(|item| {
        entry
            .formats
            .contains(&(item.format().clone(), item.content().size_bytes()))
    });
    if !same_sizes {
        return Ok(false);
    }
    for item in contents {
        let Some(stored) = history::stored_content(db, &newest, Kind::of(item.format()))? else {
            return Ok(false);
        };
        let same = same_bytes(item.content(), &stored, COMPARED_BYTES)
            .map_err(|error| format!("compare the copy with the newest entry: {error}"))?;
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the two blobs hold the same bytes, read `part` bytes at a time.
fn same_bytes(left: &Blob, right: &Blob, part: u32) -> Result<bool, BlobError> {
    let mut at = 0;
    loop {
        // A read comes short only at the end of a blob.
        let read = left.read_at(at, part)?;
        if read != right.read_at(at, part)? {
            return Ok(false);
        }
        if read.is_empty() {
            return Ok(true);
        }
        at += read.len() as u64;
    }
}

/// The first 128 bits of the blake3 hash of the formats in hex, which no two
/// copies share by chance. The formats are sorted by name so that their order
/// does not count. The length goes before each name and each content, so that
/// two different copies never hash the same bytes.
fn content_id(contents: &[ClipItem]) -> io::Result<String> {
    let mut sorted: Vec<&ClipItem> = contents.iter().collect();
    sorted.sort_by_key(|item| kind_name(Kind::of(item.format())));

    let mut hasher = blake3::Hasher::new();
    for item in sorted {
        let content = item.content();
        // The same bytes under two picture formats are two copies.
        let name = match item.format() {
            ClipFormat::Image(format) => format!("image {}", picture_name(format)),
            other => kind_name(Kind::of(other)).to_owned(),
        };
        let name = name.as_bytes();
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
        if *item.format() == ClipFormat::Files {
            excerpt.files = Some(item.read_paths().map_err(io::Error::other)?);
            continue;
        }
        let text = || read_text_start(item.content());
        match item.format() {
            ClipFormat::Text => excerpt.text = Some(text()?),
            ClipFormat::Html => excerpt.html = Some(text()?),
            ClipFormat::Rtf => excerpt.rtf = Some(text()?),
            ClipFormat::Image(format) => {
                excerpt.image = Some(Picture {
                    format: format.clone(),
                    size: images::info(item.content()).ok().map(|info| info.size),
                });
            }
            ClipFormat::Files => unreachable!("read above"),
        }
    }
    Ok(excerpt)
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
