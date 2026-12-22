// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The formats of the history as Linux types: which offered types are
//! read for each format, how an answer becomes the stored bytes, and
//! which types a write offers.
//!
//! Reads take only these types, never every offered one. `STRING` is
//! Latin-1 under ICCCM, so it is neither read nor written.

use crate::ClipFormat;
use crate::linux::file_list;
use crate::linux::limits::ReadFailure;

pub(crate) const TEXT_READ_TYPES: &[&str] =
    &["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const HTML_READ_TYPES: &[&str] = &["text/html"];
pub(crate) const RTF_READ_TYPES: &[&str] = &["text/rtf", "text/richtext"];
pub(crate) const FILES_READ_TYPES: &[&str] = &["text/uri-list", "x-special/gnome-copied-files"];
pub(crate) const IMAGE_READ_TYPES: &[&str] = &["image/png"];

/// Every format, in the order a change lists them.
const FORMATS: [ClipFormat; 5] = [
    ClipFormat::Text,
    ClipFormat::Html,
    ClipFormat::Rtf,
    ClipFormat::Files,
    ClipFormat::Image,
];

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The types a format is read from, the most wanted first.
fn read_types(format: ClipFormat) -> &'static [&'static str] {
    match format {
        ClipFormat::Text => TEXT_READ_TYPES,
        ClipFormat::Html => HTML_READ_TYPES,
        ClipFormat::Rtf => RTF_READ_TYPES,
        ClipFormat::Files => FILES_READ_TYPES,
        ClipFormat::Image => IMAGE_READ_TYPES,
    }
}

/// For each format with an offered type, the offered types of its row,
/// in row order.
pub(crate) fn read_plan(offered: &[&str]) -> Vec<(ClipFormat, Vec<&'static str>)> {
    FORMATS
        .into_iter()
        .filter_map(|format| {
            let types: Vec<&'static str> = read_types(format)
                .iter()
                .copied()
                .filter(|wanted| offered.contains(wanted))
                .collect();
            (!types.is_empty()).then_some((format, types))
        })
        .collect()
}

/// The answer to a read of `mime` turned into the stored bytes of
/// `format`. Text must be UTF-8 (`text/plain` without a charset is taken
/// as UTF-8 too), files become JSON, PNG must start with its signature.
/// An answer that is empty or fails its check counts as `Refused`: on
/// X11 the next type of the row is then tried, on data-control the
/// format is missing.
pub(crate) fn stored_bytes(
    format: ClipFormat,
    mime: &str,
    answer: Vec<u8>,
) -> Result<Vec<u8>, ReadFailure> {
    if answer.is_empty() {
        return Err(ReadFailure::Refused);
    }
    let stored = match format {
        ClipFormat::Text | ClipFormat::Html | ClipFormat::Rtf => {
            std::str::from_utf8(&answer).is_ok().then_some(answer)
        }
        ClipFormat::Files => {
            let paths = if mime == "x-special/gnome-copied-files" {
                file_list::decode_gnome_copied_files(&answer)
            } else {
                file_list::decode_uri_list(&answer)
            };
            file_list::paths_to_json(&paths)
        }
        ClipFormat::Image => answer.starts_with(PNG_SIGNATURE).then_some(answer),
    };
    stored.ok_or(ReadFailure::Refused)
}

/// Who serves a write. The route decides one difference: X11 also
/// writes `UTF8_STRING`, the text type X clients ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    X11,
    DataControl,
}

/// The types and bytes a write offers for these formats, never
/// `STRING`. The marker is not among them: the `write` paths append it
/// themselves.
pub(crate) fn write_items(
    route: Route,
    items: Vec<(ClipFormat, Vec<u8>)>,
) -> Vec<(String, Vec<u8>)> {
    let mut offered = Vec::new();
    for (format, bytes) in items {
        match format {
            ClipFormat::Text => {
                offered.push(("text/plain;charset=utf-8".to_owned(), bytes.clone()));
                if route == Route::X11 {
                    offered.push(("UTF8_STRING".to_owned(), bytes.clone()));
                }
                offered.push(("text/plain".to_owned(), bytes));
            }
            ClipFormat::Html => offered.push(("text/html".to_owned(), bytes)),
            ClipFormat::Rtf => offered.push(("text/rtf".to_owned(), bytes)),
            ClipFormat::Files => {
                let paths = file_list::json_to_paths(&bytes);
                let uri_list = file_list::encode_uri_list(&paths).into_bytes();
                offered.push(("text/uri-list".to_owned(), uri_list.clone()));
                // Dolphin offers the same list under KDE's own type.
                offered.push(("application/x-kde4-urilist".to_owned(), uri_list));
                offered.push((
                    "x-special/gnome-copied-files".to_owned(),
                    file_list::encode_gnome_copied_files(&paths).into_bytes(),
                ));
            }
            ClipFormat::Image => offered.push(("image/png".to_owned(), bytes)),
        }
    }
    offered
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
