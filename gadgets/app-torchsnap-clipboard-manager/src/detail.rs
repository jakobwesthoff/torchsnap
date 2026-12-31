// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pane beside the list: what the selected entry holds, and facts about
//! it.
//!
//! The pane names a stored picture by the key of its blob, and the host reads
//! and scales it. The gadget itself reads the start of a text, the header of
//! a picture and the list of files.

use std::path::Path;

use torchsnap_gadget_sdk::clipboard::{ClipFormat, ClipItem};
use torchsnap_gadget_sdk::limits::MAX_STORED_IMAGE_BYTES;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::SqlHandle;

use crate::content::{png_dimensions, read_image_header, read_text_start};
use crate::describe::{counted, format_label};
use crate::history::{self, Entry, blob_key};
use crate::view::HistoryMsg;

/// The most files the pane lists; it counts the rest below them.
const MAX_FILE_FACTS: usize = 64;

/// The selected entry with what the pane shows of it.
pub struct Detail {
    entry: Entry,
    body: Body,
}

enum Body {
    /// The text of the entry, or its markup when it has no text. It is cleaned
    /// here, as a tree is built again at every key press.
    Text(ui::Block),
    Image {
        /// The key of the picture's blob. `None` for one too large for the
        /// host to draw.
        picture: Option<String>,
        /// Width and height, `None` when the header cannot be read.
        size: Option<(u32, u32)>,
    },
    Files {
        /// The key of the icon the copy carries.
        icon: Option<String>,
        /// The paths the pane lists.
        listed: Vec<String>,
        /// How many files the copy holds.
        count: usize,
    },
    /// The content to show is not there.
    Missing,
}

/// Loads what the pane shows of the entry `id`. `None` when the history holds
/// no such entry.
pub fn load(db: &SqlHandle, id: &str) -> Result<Option<Detail>, String> {
    let Some(entry) = history::entry(db, id)? else {
        return Ok(None);
    };
    let body = match entry.primary_format {
        ClipFormat::Image => image_body(db, &entry)?,
        ClipFormat::Files => files_body(db, &entry)?,
        _ => text_body(db, &entry)?,
    };
    Ok(Some(Detail { entry, body }))
}

/// The size of the entry's content of `format`.
fn size_of(entry: &Entry, format: ClipFormat) -> Option<u64> {
    entry
        .formats
        .iter()
        .find(|(stored, _)| *stored == format)
        .map(|&(_, size)| size)
}

/// The key of the entry's picture, unless it has none or the host would not
/// draw one of its size.
fn drawable_picture(entry: &Entry) -> Option<String> {
    size_of(entry, ClipFormat::Image)
        .filter(|&size| size <= MAX_STORED_IMAGE_BYTES)
        .map(|_| blob_key(&entry.id, ClipFormat::Image))
}

fn image_body(db: &SqlHandle, entry: &Entry) -> Result<Body, String> {
    let Some(content) = history::stored_content(db, &entry.id, ClipFormat::Image)? else {
        return Ok(Body::Missing);
    };
    let header = read_image_header(&content)
        .map_err(|error| format!("read the size of the image: {error}"))?;
    Ok(Body::Image {
        picture: drawable_picture(entry),
        size: png_dimensions(&header),
    })
}

fn files_body(db: &SqlHandle, entry: &Entry) -> Result<Body, String> {
    let Some(content) = history::stored_content(db, &entry.id, ClipFormat::Files)? else {
        return Ok(Body::Missing);
    };
    let mut paths = ClipItem::new(ClipFormat::Files, content)
        .read_paths()
        .map_err(|error| format!("read the list of files: {error}"))?;
    // A copy may hold tens of thousands of files, and the pane stays as long
    // as the entry is selected.
    let count = paths.len();
    paths.truncate(MAX_FILE_FACTS);
    paths.shrink_to_fit();
    Ok(Body::Files {
        icon: drawable_picture(entry),
        listed: paths,
        count,
    })
}

fn text_body(db: &SqlHandle, entry: &Entry) -> Result<Body, String> {
    // The text of a copy reads better than its markup.
    for format in [ClipFormat::Text, entry.primary_format] {
        let Some(content) = history::stored_content(db, &entry.id, format)? else {
            continue;
        };
        let text = read_text_start(&content)
            .map_err(|error| format!("read the text of the entry: {error}"))?;
        if !text.is_empty() {
            // Without the cut `Block` would end a long text in an ellipsis.
            let cut: String = text.chars().take(ui::text::MAX_BLOCK_CHARS).collect();
            return Ok(Body::Text(ui::Block::sanitized(&cut)));
        }
    }
    Ok(Body::Missing)
}

impl Detail {
    /// The id of the entry the pane shows.
    pub fn id(&self) -> &str {
        &self.entry.id
    }

    /// What the entry holds in a scroll area that Ctrl+D and Ctrl+U scroll
    /// from the search field, and under it, out of the scrolling, its facts.
    /// The scroll area is keyed by the entry, so its offset holds from tree
    /// to tree and another entry's detail starts at its top.
    pub fn tree(&self) -> ui::Primitive<HistoryMsg> {
        let padded = ui::column(ui::Column {
            gap: 12.0,
            padding: points(
                ui::DETAIL_PADDING,
                ui::DETAIL_PADDING,
                ui::DETAIL_PADDING,
                0.0,
            ),
            ..ui::Column::new(self.content())
        });
        let footer = ui::column(ui::Column {
            gap: 12.0,
            padding: points(
                ui::DETAIL_PADDING,
                ui::DETAIL_PADDING,
                12.0,
                ui::DETAIL_PADDING,
            ),
            ..ui::Column::new(vec![
                ui::horizontal_divider(),
                ui::facts(ui::Facts {
                    layout: ui::FactsLayout::Cells,
                    ..ui::Facts::new(self.facts())
                }),
            ])
        });
        // The detail fills the pane's height, so the facts stand at its
        // bottom.
        ui::column(ui::Column {
            fill: true,
            ..ui::Column::new(vec![
                ui::scroll_area(self.entry.id.as_str(), vec![padded]).scrolled_by_search_field(),
                footer,
            ])
        })
    }

    fn content(&self) -> Vec<ui::Primitive<HistoryMsg>> {
        match &self.body {
            Body::Text(text) => vec![ui::code(ui::Code {
                wrap: true,
                ..ui::Code::new("text", text.clone())
            })],
            Body::Image {
                picture: Some(key),
                size,
            } => vec![full_width(picture_of(key, "Copied image"), *size)],
            Body::Files {
                icon,
                listed,
                count,
            } => file_list(icon.as_deref(), listed, *count),
            Body::Image { picture: None, .. } | Body::Missing => vec![muted("No preview")],
        }
    }

    fn facts(&self) -> Vec<ui::Fact> {
        let fact = |label: &str, value: ui::FactValue| ui::Fact {
            label: label.into(),
            value,
        };
        let mut facts = vec![
            fact(
                "Type",
                ui::FactValue::Text(format_label(self.entry.primary_format).into()),
            ),
            fact(
                "Copied",
                ui::FactValue::Time {
                    unix_seconds: self.entry.copied_at,
                },
            ),
        ];
        if let Body::Image {
            size: Some((width, height)),
            ..
        } = self.body
        {
            let size = format!("{width} × {height}");
            facts.push(fact("Size", ui::FactValue::Text(size.into())));
        }
        facts
    }
}

/// Padding of `left`, `right`, `top` and `bottom` points.
fn points(left: f32, right: f32, top: f32, bottom: f32) -> ui::Edges<f32> {
    ui::Edges {
        top,
        right,
        bottom,
        left,
    }
}

/// A secondary line of text, such as the count of the copied files.
fn muted(text: &str) -> ui::Primitive<HistoryMsg> {
    ui::Primitive::from(ui::primitives::TextProps {
        text: ui::Block::sanitized(text),
        color: ui::tokens::Color::TextSecondary,
        ..ui::primitives::TextProps::default()
    })
}

/// The picture in the blob `key`.
fn picture_of(key: &str, alt: &str) -> ui::Primitive<HistoryMsg> {
    ui::Primitive::from(ui::primitives::ImageProps {
        source: ui::primitives::ImageSource::Blob(key.to_owned()),
        alt: ui::primitives::Alt::Text(alt.into()),
        fit: ui::tokens::ImageFit::Contain,
    })
}

/// `image` across the content's full width, as high as the aspect of `size`
/// asks, which the content's scroll area scrolls when it is taller than the
/// pane. An aspect past the range a box takes is held to it, and the image,
/// contained, shows whole inside. Without a size the box is square.
fn full_width(
    image: ui::Primitive<HistoryMsg>,
    size: Option<(u32, u32)>,
) -> ui::Primitive<HistoryMsg> {
    let aspect = size.map_or(1.0, |(width, height)| {
        (width as f32 / height as f32).clamp(*ui::ASPECT.start(), *ui::ASPECT.end())
    });
    ui::Primitive::from(ui::primitives::DivProps {
        sizing: ui::primitives::Sizing {
            size: ui::Dimensions {
                width: ui::Size::Fraction(1.0),
                height: ui::Size::Auto,
            },
            shrink: 0.0,
            aspect: Some(aspect),
            ..ui::primitives::Sizing::default()
        },
        children: vec![image],
        ..ui::primitives::DivProps::default()
    })
}

/// The copied files, each by its name and folder, under the icon of the copy
/// and their count.
fn file_list(
    icon: Option<&str>,
    listed: &[String],
    count: usize,
) -> Vec<ui::Primitive<HistoryMsg>> {
    let facts = listed
        .iter()
        .map(|path| {
            let path = Path::new(path);
            let name = path.file_name().unwrap_or(path.as_os_str());
            let folder = path.parent().unwrap_or(Path::new(""));
            ui::Fact {
                label: name.to_string_lossy().as_ref().into(),
                value: ui::FactValue::Text(folder.to_string_lossy().as_ref().into()),
            }
        })
        .collect();
    let icon = match icon {
        Some(key) => picture_of(key, "File icon"),
        None => ui::Primitive::from(ui::primitives::IconProps {
            icon: Icon::Hero("document-duplicate".into()),
            size: ui::tokens::IconSize::Lg,
            color: ui::tokens::Color::Text,
            color_in: Default::default(),
            label: None,
        }),
    };
    let mut list = vec![
        icon,
        muted(&counted(count, "file", "files")),
        ui::facts(ui::Facts::new(facts)),
    ];
    let rest = count - listed.len();
    if rest > 0 {
        let rest = counted(rest, "more file", "more files");
        list.push(muted(&format!("and {rest}")));
    }
    list
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
