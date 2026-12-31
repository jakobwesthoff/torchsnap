// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The formats of the history as Linux types: which offered types are
//! read for each format, how an answer becomes a format's content, and
//! which types a write offers.
//!
//! Reads take only these types, never every offered one. A picture is read
//! in one type: the first of [`IMAGE_READ_TYPES`] that is offered, else the
//! first other picture type. `STRING` is Latin-1 under ICCCM, so it is
//! neither read nor written.

use crate::linux::file_list;
use crate::linux::limits::ReadFailure;
use crate::linux::marks::{PASSWORD_HINT_TYPE, SECRET_HINT};
use crate::marks::OWN_WRITE_TYPE;
use crate::{ClipContent, ClipFormat, ClipboardError, ImageFormat, WriteMarks};

pub(crate) const TEXT_READ_TYPES: &[&str] =
    &["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const HTML_READ_TYPES: &[&str] = &["text/html"];
pub(crate) const RTF_READ_TYPES: &[&str] = &["text/rtf", "text/richtext"];
pub(crate) const FILES_READ_TYPES: &[&str] = &["text/uri-list", "x-special/gnome-copied-files"];
/// The picture types that are asked for by name, the most wanted first.
pub(crate) const IMAGE_READ_TYPES: &[&str] = &[
    "image/png",
    "image/webp",
    "image/jpeg",
    "image/gif",
    "image/tiff",
    "image/bmp",
];

/// The longest name of a picture type that is read or written. It is the
/// bound the gadget API has for the name.
const MAX_TYPE_NAME_BYTES: usize = 255;

/// Whether `name` is taken for a picture type, when reading and when writing.
fn is_picture_type(name: &str) -> bool {
    name.starts_with("image/")
        && name.len() <= MAX_TYPE_NAME_BYTES
        && name.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The type the picture of an offer is read in.
fn picture_read_type<'a>(offered: &[&'a str]) -> Option<&'a str> {
    let offers = |wanted: &&str| offered.iter().copied().find(|name| name == wanted);
    IMAGE_READ_TYPES
        .iter()
        .find_map(offers)
        .or_else(|| offered.iter().copied().find(|name| is_picture_type(name)))
}

/// The format of the bytes offered as the picture type `mime`.
fn picture_format(mime: &str) -> ImageFormat {
    match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/tiff" => ImageFormat::Tiff,
        "image/bmp" => ImageFormat::Bmp,
        other => ImageFormat::Other(other.to_owned()),
    }
}

/// Every format, in the order a change reads and lists them. A change
/// that is too large loses the later ones first.
const FORMATS: [ClipFormat; 5] = [
    ClipFormat::Text,
    ClipFormat::Files,
    ClipFormat::Html,
    ClipFormat::Rtf,
    ClipFormat::Image,
];

/// The offered types a format is read from, the most wanted first.
fn offered_types<'a>(format: ClipFormat, offered: &[&'a str]) -> Vec<&'a str> {
    let row = match format {
        ClipFormat::Text => TEXT_READ_TYPES,
        ClipFormat::Html => HTML_READ_TYPES,
        ClipFormat::Rtf => RTF_READ_TYPES,
        ClipFormat::Files => FILES_READ_TYPES,
        ClipFormat::Image => return picture_read_type(offered).into_iter().collect(),
    };
    row.iter()
        .filter_map(|wanted| offered.iter().copied().find(|name| name == wanted))
        .collect()
}

/// For each format with an offered type to read it from, those types, the
/// most wanted first.
pub(crate) fn read_plan<'a>(offered: &[&'a str]) -> Vec<(ClipFormat, Vec<&'a str>)> {
    FORMATS
        .into_iter()
        .filter_map(|format| {
            let types = offered_types(format, offered);
            (!types.is_empty()).then_some((format, types))
        })
        .collect()
}

/// The answer to a read of `mime` as the content of `format`. Text must
/// be UTF-8 (`text/plain` without a charset is taken as UTF-8 too) and a
/// file list must hold a local file. A picture is taken as its type says.
/// An answer that is empty or fails its check counts as `Refused`: on
/// X11 the next type of the row is then tried, on data-control the
/// format is missing.
pub(crate) fn content_of(
    format: ClipFormat,
    mime: &str,
    answer: Vec<u8>,
) -> Result<ClipContent, ReadFailure> {
    if answer.is_empty() {
        return Err(ReadFailure::Refused);
    }
    let content = match format {
        ClipFormat::Text => String::from_utf8(answer).ok().map(ClipContent::Text),
        ClipFormat::Html => String::from_utf8(answer).ok().map(ClipContent::Html),
        ClipFormat::Rtf => String::from_utf8(answer).ok().map(ClipContent::Rtf),
        ClipFormat::Files => {
            let paths = if mime == "x-special/gnome-copied-files" {
                file_list::decode_gnome_copied_files(&answer)
            } else {
                file_list::decode_uri_list(&answer)
            };
            (!paths.is_empty()).then_some(ClipContent::Files(paths))
        }
        ClipFormat::Image => Some(ClipContent::Image {
            format: picture_format(mime),
            bytes: answer,
        }),
    };
    content.ok_or(ReadFailure::Refused)
}

/// Who serves a write. The route decides one difference: X11 also
/// writes `UTF8_STRING`, the text type X clients ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    X11,
    DataControl,
}

/// The type a picture of `format` is offered as.
fn picture_type(format: &ImageFormat) -> Result<&str, ClipboardError> {
    Ok(match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Webp => "image/webp",
        ImageFormat::Gif => "image/gif",
        ImageFormat::Tiff => "image/tiff",
        ImageFormat::Bmp => "image/bmp",
        ImageFormat::Other(name) if is_picture_type(name) => name,
        ImageFormat::Other(name) => return Err(ClipboardError::NoPictureType(name.clone())),
    })
}

/// The types and bytes a write offers for these contents, never
/// `STRING`, followed by the types of `marks`.
pub(crate) fn write_items(
    route: Route,
    contents: Vec<ClipContent>,
    marks: &WriteMarks,
) -> Result<Vec<(String, Vec<u8>)>, ClipboardError> {
    let mut offered = Vec::new();
    for content in contents {
        match content {
            ClipContent::Text(text) => {
                let bytes = text.into_bytes();
                offered.push(("text/plain;charset=utf-8".to_owned(), bytes.clone()));
                if route == Route::X11 {
                    offered.push(("UTF8_STRING".to_owned(), bytes.clone()));
                }
                offered.push(("text/plain".to_owned(), bytes));
            }
            ClipContent::Html(html) => offered.push(("text/html".to_owned(), html.into_bytes())),
            ClipContent::Rtf(rtf) => offered.push(("text/rtf".to_owned(), rtf.into_bytes())),
            ClipContent::Files(paths) => {
                let uri_list = file_list::encode_uri_list(&paths).into_bytes();
                offered.push(("text/uri-list".to_owned(), uri_list.clone()));
                // Dolphin offers the same list under KDE's own type.
                offered.push(("application/x-kde4-urilist".to_owned(), uri_list));
                offered.push((
                    "x-special/gnome-copied-files".to_owned(),
                    file_list::encode_gnome_copied_files(&paths).into_bytes(),
                ));
            }
            ClipContent::Image { format, bytes } => {
                offered.push((picture_type(&format)?.to_owned(), bytes));
            }
        }
    }
    if marks.own_write {
        offered.push((OWN_WRITE_TYPE.to_owned(), Vec::new()));
    }
    if marks.concealed {
        offered.push((PASSWORD_HINT_TYPE.to_owned(), SECRET_HINT.to_vec()));
    }
    Ok(offered)
}

#[cfg(test)]
#[path = "formats_tests.rs"]
mod tests;
