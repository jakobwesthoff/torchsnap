// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the history shows and searches of a copy: the format that stands
//! for it, its title and the text the search index takes.

use std::io;
use std::path::Path;

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::ui::text::{clean_block_text, is_blank};

use crate::markup::{html_to_text, rtf_to_text};
use crate::search::{is_accent_mark, is_separator};

/// The most characters of a copy that are indexed. Titles are made of at most
/// as many from the start of the copy.
pub const MAX_INDEX_CHARS: usize = 128_000;

/// The most characters of a text a title shows.
const MAX_TITLE_CHARS: usize = 40;

/// The most bytes of a text or of markup that are read. A character has at
/// most four bytes, so this holds as many characters as the index takes.
/// The detail shows at most as many characters, so it reads the same start.
/// Tags and runs of separators count here though the index text drops them,
/// so the search can miss the end of long markup or of deeply indented text.
const MAX_TEXT_BYTES: u32 = 4 * MAX_INDEX_CHARS as u32;

/// The bytes a PNG's size is read from.
const PNG_HEADER_BYTES: u32 = 24;

/// The part of a copy its description is made of. A format the
/// copy does not have is `None`.
#[derive(Debug, Clone, Default)]
pub struct Excerpt {
    pub text: Option<String>,
    pub files: Option<Vec<String>>,
    pub html: Option<String>,
    pub rtf: Option<String>,
    /// The PNG, or at least its start, which holds its size.
    pub image: Option<Vec<u8>>,
}

impl Excerpt {
    /// The format that stands for the entry in the list, the detail and
    /// the statistics. Files come first, as a file manager also offers
    /// their paths as text and their icon as an image. Plain text comes
    /// last, as most copies carry it beside something richer.
    fn primary_format(&self) -> ClipFormat {
        if self.files.is_some() {
            ClipFormat::Files
        } else if self.image.is_some() {
            ClipFormat::Image
        } else if self.html.is_some() {
            ClipFormat::Html
        } else if self.rtf.is_some() {
            ClipFormat::Rtf
        } else {
            ClipFormat::Text
        }
    }
}

/// The start of a text or of markup, as far as the history looks into it.
pub fn read_text_start(content: &Blob) -> io::Result<String> {
    let start = read_start(content, MAX_TEXT_BYTES)?;
    Ok(String::from_utf8_lossy(&start).into_owned())
}

/// The start of an image, which [`png_dimensions`] reads its size from.
pub fn read_image_header(content: &Blob) -> io::Result<Vec<u8>> {
    read_start(content, PNG_HEADER_BYTES)
}

/// The first `limit` bytes, or all of a shorter content. Unlike a reader of
/// the blob this fetches no more than that from the host.
fn read_start(content: &Blob, limit: u32) -> io::Result<Vec<u8>> {
    content.read_at(0, limit).map_err(io::Error::other)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub primary_format: ClipFormat,
    pub title: String,
    pub index_text: String,
}

/// Title and index text come from the first of: files, text, image,
/// markup. This order differs from the one of the primary format, so that
/// a picture with a caption is found and titled by its caption.
pub fn describe(excerpt: &Excerpt) -> Description {
    let primary_format = excerpt.primary_format();

    let (title, index_text) = if let Some(paths) = &excerpt.files {
        let names = file_names(paths);
        // The paths follow the names, so a folder is found too.
        let mut index_text = names.clone();
        for path in paths {
            index_text.push('\n');
            index_text.push_str(path);
        }
        (title_of_text(&names), index_text)
    } else if let Some(text) = &excerpt.text {
        (title_of_text(&cut_to_index(text)), text.clone())
    } else if let Some(png) = &excerpt.image {
        let title = match png_dimensions(png) {
            Some((width, height)) => format!("Image ({width}×{height})"),
            None => "Image".to_owned(),
        };
        (title.clone(), title)
    } else {
        let markup = excerpt
            .html
            .as_deref()
            .map(html_to_text)
            .or_else(|| excerpt.rtf.as_deref().map(rtf_to_text))
            .unwrap_or_default();
        (String::new(), markup)
    };

    // An empty text, and markup alone, have no title of their own.
    let title = if title.is_empty() {
        format_label(primary_format).to_owned()
    } else {
        title
    };

    Description {
        primary_format,
        title,
        index_text: cut_to_index(&collapse_separators(&index_text)),
    }
}

pub fn format_label(format: ClipFormat) -> &'static str {
    match format {
        ClipFormat::Text => "Text",
        ClipFormat::Html => "HTML",
        ClipFormat::Rtf => "Rich Text",
        ClipFormat::Files => "Files",
        ClipFormat::Image => "Image",
    }
}

/// Width and height from the IHDR chunk, which every PNG starts with
/// after its signature. `None` for other bytes.
pub fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    let header: &[u8; 24] = png.first_chunk()?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n") || &header[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u32::from_be_bytes(std::array::from_fn(|i| header[at + i]));
    let (width, height) = (side(16), side(20));
    (width > 0 && height > 0).then_some((width, height))
}

/// `text` with one space for each run of separators. A query is split at them,
/// so no term matches one, and the indexes need not hold them. Accent marks
/// stay, as [`is_accent_mark`] explains.
fn collapse_separators(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut separated = false;
    for c in text.chars() {
        let separates = is_separator(c) && !is_accent_mark(c);
        if !separates {
            collapsed.push(c);
        } else if !separated {
            collapsed.push(' ');
        }
        separated = separates;
    }
    collapsed
}

fn cut_to_index(text: &str) -> String {
    text.chars().take(MAX_INDEX_CHARS).collect()
}

/// The names of copied files, without their folders to keep the row
/// short, and their count when there are several.
fn file_names(paths: &[String]) -> String {
    let names: Vec<&str> = paths
        .iter()
        .map(|path| {
            Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(path)
        })
        .collect();

    match names[..] {
        // A list without a path leaves the title to the format's label.
        [] => String::new(),
        [name] => name.to_owned(),
        _ => format!("{} files: {}", names.len(), names.join(", ")),
    }
}

/// The title of `text`: its line, or what it holds when it shows nothing.
/// Empty for an empty text.
fn title_of_text(text: &str) -> String {
    let line = title_line(text);
    if line.is_empty() {
        blank_title(text).unwrap_or_default()
    } else {
        line
    }
}

/// One line from the first visible character, with each run of whitespace,
/// line breaks included, as one space, cut at [`MAX_TITLE_CHARS`]. Empty for
/// a text that shows nothing.
///
/// The host removes line breaks from a title without leaving a space, so they
/// become spaces here. Invisible characters go before the cut, so they do not
/// use up its length. A joiner shows nothing on its own, so none starts the
/// line.
fn title_line(text: &str) -> String {
    let cleaned = clean_block_text(text);
    let shows_nothing =
        |c: char| c.is_whitespace() || matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}');
    let mut line = String::new();
    // One character past the cut is enough to know whether to cut.
    let mut chars = 0;
    for word in cleaned.split_whitespace() {
        let word = if line.is_empty() {
            word.trim_start_matches(shows_nothing)
        } else {
            word
        };
        if word.is_empty() {
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
            chars += 1;
        }
        line.push_str(word);
        chars += word.chars().count();
        if chars > MAX_TITLE_CHARS {
            break;
        }
    }
    if let Some((end, _)) = line.char_indices().nth(MAX_TITLE_CHARS) {
        line.truncate(end);
        line.push('…');
    }
    line
}

/// `n` and the noun in its number: "1 file", "2 files".
pub fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A title for a text that shows nothing, by what it holds. `None` for an
/// empty text and for one that shows something.
fn blank_title(text: &str) -> Option<String> {
    if text.is_empty() || !is_blank(text) {
        return None;
    }
    if text.chars().all(|c| matches!(c, '\n' | '\r')) {
        // `\r\n` is one line break.
        let breaks = text.replace("\r\n", "\n").chars().count();
        return Some(counted(breaks, "line break", "line breaks"));
    }
    let count = text.chars().count();
    Some(if text.chars().all(|c| c == ' ') {
        counted(count, "space", "spaces")
    } else if text.chars().all(|c| c == '\t') {
        counted(count, "tab", "tabs")
    } else {
        format!("Blank text ({})", counted(count, "character", "characters"))
    })
}

#[cfg(test)]
#[path = "describe_tests.rs"]
mod tests;
