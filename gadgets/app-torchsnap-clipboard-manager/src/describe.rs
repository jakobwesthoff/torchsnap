// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the history shows and searches of a copy: the format that stands
//! for it, its title and the text the search index takes.

use std::path::Path;

use torchsnap_gadget_sdk::ui::text::{clean_block_text, is_blank};

use crate::markup::{html_to_text, rtf_to_text};

/// The most characters of a copy that are indexed. Titles are made of the
/// same cut text.
pub const MAX_INDEX_CHARS: usize = 128_000;

/// The most characters of a text a title shows.
const MAX_TITLE_CHARS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipFormat {
    Text,
    Files,
    Html,
    Rtf,
    Image,
}

impl ClipFormat {
    /// The name the database has for the format, in its rows and in the
    /// keys of its blobs.
    pub fn name(self) -> &'static str {
        match self {
            ClipFormat::Text => "text",
            ClipFormat::Files => "files",
            ClipFormat::Html => "html",
            ClipFormat::Rtf => "rtf",
            ClipFormat::Image => "image",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [
            ClipFormat::Text,
            ClipFormat::Files,
            ClipFormat::Html,
            ClipFormat::Rtf,
            ClipFormat::Image,
        ]
        .into_iter()
        .find(|format| format.name() == name)
    }
}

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
        (title_of_text(&names), cut_to_index(&index_text))
    } else if let Some(text) = &excerpt.text {
        let text = cut_to_index(text);
        (title_of_text(&text), text)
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
        (String::new(), cut_to_index(&markup))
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
        index_text,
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

/// A title for a text that shows nothing, by what it holds. `None` for an
/// empty text and for one that shows something.
fn blank_title(text: &str) -> Option<String> {
    if text.is_empty() || !is_blank(text) {
        return None;
    }
    let counted =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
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
