// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the history shows and searches of a copy: the format that stands
//! for it, its title and the text the search index takes.

use std::path::Path;

use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::images::{ImageFormat, ImageSize};
use torchsnap_gadget_sdk::ui::text::{clean_block_text, is_blank};

use crate::markup::{html_to_text, rtf_to_text};
use crate::search::{is_accent_mark, is_separator};

/// The most characters of a copy that are indexed. Titles are made of at most
/// as many from the start of the copy.
pub const MAX_INDEX_CHARS: usize = 128_000;

/// The most characters of a text a title shows.
const MAX_TITLE_CHARS: usize = 40;

/// The part of a copy its description is made of. A format the
/// copy does not have is `None`.
#[derive(Debug, Clone, Default)]
pub struct Excerpt {
    pub text: Option<String>,
    pub files: Option<Vec<String>>,
    pub html: Option<String>,
    pub rtf: Option<String>,
    pub image: Option<Picture>,
}

/// What the description takes of a copied picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub format: ImageFormat,
    /// Width and height as shown, `None` for a picture that Torchsnap cannot
    /// read.
    pub size: Option<ImageSize>,
}

/// A [`ClipFormat`] without the format of its picture. An entry holds one
/// content of each kind, and one of its kinds stands for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    Files,
    Html,
    Rtf,
    Image,
}

impl Kind {
    pub fn of(format: &ClipFormat) -> Self {
        match format {
            ClipFormat::Text => Self::Text,
            ClipFormat::Files => Self::Files,
            ClipFormat::Html => Self::Html,
            ClipFormat::Rtf => Self::Rtf,
            ClipFormat::Image(_) => Self::Image,
        }
    }
}

impl Excerpt {
    /// The format that stands for the entry in the list, the detail and
    /// the statistics. Files come first, as a file manager also offers
    /// their paths as text and their icon as an image. Plain text comes
    /// last, as most copies carry it beside something richer.
    fn primary_format(&self) -> Kind {
        if self.files.is_some() {
            Kind::Files
        } else if self.image.is_some() {
            Kind::Image
        } else if self.html.is_some() {
            Kind::Html
        } else if self.rtf.is_some() {
            Kind::Rtf
        } else {
            Kind::Text
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    pub primary_format: Kind,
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
    } else if let Some(picture) = &excerpt.image {
        let title = picture_title(picture);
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

/// The title of a copy that holds a picture and no text: its size, or for one
/// that Torchsnap cannot read the short name of its format.
fn picture_title(picture: &Picture) -> String {
    if let Some(size) = picture.size {
        return format!("Image ({}×{})", size.width, size.height);
    }
    let short = match &picture.format {
        ImageFormat::Png => "PNG".to_owned(),
        ImageFormat::Jpeg => "JPEG".to_owned(),
        ImageFormat::Webp => "WEBP".to_owned(),
        ImageFormat::Gif => "GIF".to_owned(),
        ImageFormat::Tiff => "TIFF".to_owned(),
        ImageFormat::Bmp => "BMP".to_owned(),
        // `image/heic`, `public.heic`, `image/svg+xml` and `public.svg-image`
        // give HEIC, HEIC, SVG and SVG.
        ImageFormat::Other(name) => {
            let last = name.rsplit(['/', '.']).next().unwrap_or_default();
            let short = last.split('+').next().unwrap_or_default();
            short.strip_suffix("-image").unwrap_or(short).to_uppercase()
        }
    };
    if short.is_empty() {
        "Image".to_owned()
    } else {
        format!("Image ({short})")
    }
}

pub fn format_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "Text",
        Kind::Html => "HTML",
        Kind::Rtf => "Rich Text",
        Kind::Files => "Files",
        Kind::Image => "Image",
    }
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
