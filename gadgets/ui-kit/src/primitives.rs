// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The props of every primitive. They are the wire types: a node is
//! `{"<primitive>": <props>}`, and a field left out takes its default.
//!
//! A primitive that holds other nodes is generic over the node type `N`
//! and holds them in its props, `children` of a `div` or `child` of an
//! actionable. The wire tree holds wire nodes there, the GPUI backend
//! elements, so the wire keeps the children inside the primitive's object
//! without `#[serde(flatten)]`. `map_nodes` turns one into the other.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::check::{ASPECT, BORDER_WIDTH, CELL_WIDTH, GRID_TRACKS, ROW_HEIGHT, Report};
use crate::text::{Block, Line, clean_text};
use crate::tokens::{
    Align, Animation, Axis, Color, Display, Family, IconSize, ImageFit, Justify, Look, Overflow,
    States, TextAlign, TextSize, TimeStyle, Weight,
};
use crate::{Actions, Dimensions, Edges, Icon, Key, RowSource, Size, Space, is_default};

/// What every props type is: a wire type with a name, maybe a key, and a
/// check of the values its type cannot rule out.
pub trait PrimitiveProps: Serialize + DeserializeOwned + Clone {
    /// The primitive's name on the wire, such as "div".
    const KIND: &'static str;

    /// The key, when the primitive has one.
    fn key(&self) -> Option<&Key> {
        None
    }

    /// Reports every value outside its bounds. The nodes the props hold
    /// are not checked here: each is a primitive of its own.
    fn check(&self, report: &mut Report);
}

// =========================================================
// div
// =========================================================

// The generic props name their default functions (`Vec::new`,
// `Actions::new`, `no_command`): a plain `#[serde(default)]` on a field
// whose type holds `N` or `A` makes serde's derive ask for `N: Default` or
// `A: Default`, which neither a wire node nor a command has.

/// A flex or grid container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DivProps<N> {
    /// Needed when the `div` scrolls, so the host keeps its offset from
    /// tree to tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<Key>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub layout: Layout,
    #[serde(default, skip_serializing_if = "is_default")]
    pub sizing: Sizing,
    #[serde(default, skip_serializing_if = "is_default")]
    pub overflow: Overflow,
    #[serde(default, skip_serializing_if = "is_default")]
    pub look: Look,
    /// While the search field has focus, Ctrl+D and Ctrl+U scroll this
    /// `div`. A component or the view's author sets it on purpose, on at
    /// most one `div` in the view's base layer and at most one inside an
    /// overlay; only a `div` that scrolls vertically takes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scrolled_by_search_field: bool,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<N>,
}

// Written out: the derive would ask for `N: Default`, and an empty child
// list needs no node.
impl<N> Default for DivProps<N> {
    fn default() -> Self {
        Self {
            key: None,
            layout: Layout::default(),
            sizing: Sizing::default(),
            overflow: Overflow::default(),
            look: Look::default(),
            scrolled_by_search_field: false,
            children: Vec::new(),
        }
    }
}

impl<N> DivProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> DivProps<M> {
        DivProps {
            key: self.key,
            layout: self.layout,
            sizing: self.sizing,
            overflow: self.overflow,
            look: self.look,
            scrolled_by_search_field: self.scrolled_by_search_field,
            children: self.children.into_iter().map(&mut convert).collect(),
        }
    }
}

impl<A> crate::Primitive<A> {
    /// This `div` marked as the one Ctrl+D and Ctrl+U scroll while the
    /// search field has focus (`scrolled_by_search_field`). Any other
    /// primitive comes back unchanged: only a `div` takes the mark.
    ///
    /// No component sets the mark. The view's author marks the one
    /// scrolling `div` per layer, the base view or an overlay, and the
    /// host refuses a second marked `div` in a layer. A view with no mark
    /// scrolls its first list marked `reading` instead, and nothing when it
    /// has none.
    ///
    /// # Example
    ///
    /// The detail of a [`list_with_detail`](crate::components::list_with_detail)
    /// is a [`scroll_area`](crate::components::scroll_area), and the search
    /// field scrolls it:
    ///
    /// ```
    /// use torchsnap_ui_kit::Primitive;
    /// use torchsnap_ui_kit::components::{
    ///     List, ListEntry, ListWithDetail, list_entry, list_with_detail, scroll_area,
    /// };
    /// use torchsnap_ui_kit::primitives::TextProps;
    /// use torchsnap_ui_kit::text::{Block, Line};
    ///
    /// let clip = Primitive::<String>::from(TextProps {
    ///     text: Block::sanitized("The whole clip, line after line"),
    ///     ..TextProps::default()
    /// });
    /// let detail = scroll_area("clip-1", vec![clip]).scrolled_by_search_field();
    /// let entries = vec![list_entry(ListEntry::new("clip-1", Line::sanitized("A clip")))];
    /// let list = List::new("history", Line::sanitized("History"), entries);
    /// let _view = list_with_detail(ListWithDetail::new(list, Some(detail)));
    /// ```
    #[must_use]
    pub fn scrolled_by_search_field(mut self) -> Self {
        if let crate::Primitive::Div(props) = &mut self {
            props.scrolled_by_search_field = true;
        }
        self
    }
}

/// How a `div` places its children. The defaults are CSS's: a horizontal
/// flex line, children stretched across it, no gap, no padding.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "is_default")]
    pub display: Display,
    #[serde(default, skip_serializing_if = "is_default")]
    pub axis: Axis,
    #[serde(default, skip_serializing_if = "is_default")]
    pub align: Align,
    #[serde(default, skip_serializing_if = "is_default")]
    pub justify: Justify,
    /// The space between children, across rows and columns alike.
    #[serde(default, skip_serializing_if = "is_default")]
    pub gap: Space,
    /// The space between rows instead of `gap`, as CSS's `row-gap`: the
    /// lines of a wrapping row, or the children of a column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_gap: Option<Space>,
    /// A flex `div` starts a new line when its children do not fit, as
    /// CSS's `flex-wrap: wrap`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrap: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub padding: Edges<Space>,
}

/// How a `div` sizes itself inside its parent. The defaults are CSS's:
/// grow 0, shrink 1, basis and sizes `auto`, so an item does not shrink
/// below its content.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sizing {
    #[serde(default, skip_serializing_if = "is_default")]
    pub grow: f32,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub shrink: f32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub basis: Size,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: Dimensions<Size>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub min: Dimensions<Size>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub max: Dimensions<Size>,
    /// In a grid parent: the tracks the `div` spans.
    #[serde(default = "one_track", skip_serializing_if = "is_one_track")]
    pub span: u16,
    /// In a grid parent: the line the `div` starts at, from 1. Without it
    /// the grid places the `div` after its previous sibling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u16>,
    /// Width over height, kept when one of them comes from the layout,
    /// such as 4:3 for an image box that fills its row's width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f32>,
}

impl Default for Sizing {
    fn default() -> Self {
        Self {
            grow: 0.0,
            shrink: 1.0,
            basis: Size::Auto,
            size: Dimensions::default(),
            min: Dimensions::default(),
            max: Dimensions::default(),
            span: 1,
            start: None,
            aspect: None,
        }
    }
}

fn one() -> f32 {
    1.0
}

fn is_one(value: &f32) -> bool {
    *value == 1.0
}

fn one_track() -> u16 {
    1
}

fn is_one_track(value: &u16) -> bool {
    *value == 1
}

impl<N: Serialize + DeserializeOwned + Clone> PrimitiveProps for DivProps<N> {
    const KIND: &'static str = "div";

    fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    fn check(&self, report: &mut Report) {
        let layout = &self.layout;
        if let Display::Grid(grid) = layout.display {
            report.within_count("layout.display.grid.count", grid.count, &GRID_TRACKS);
        }
        report.space("layout.gap", layout.gap);
        if let Some(row_gap) = layout.row_gap {
            report.space("layout.row_gap", row_gap);
        }
        for (side, space) in layout.padding.sides() {
            report.space(&format!("layout.padding.{side}"), space);
        }

        let sizing = &self.sizing;
        report.factor("sizing.grow", sizing.grow);
        report.factor("sizing.shrink", sizing.shrink);
        report.size("sizing.basis", sizing.basis);
        for (name, dimensions) in [
            ("size", sizing.size),
            ("min", sizing.min),
            ("max", sizing.max),
        ] {
            report.size(&format!("sizing.{name}.width"), dimensions.width);
            report.size(&format!("sizing.{name}.height"), dimensions.height);
        }
        report.within_count("sizing.span", sizing.span, &GRID_TRACKS);
        if let Some(start) = sizing.start {
            // A line lies between two tracks, so there is one more line
            // than there can be tracks.
            report.within_count("sizing.start", start, &(1..=GRID_TRACKS.end() + 1));
        }
        if let Some(aspect) = sizing.aspect {
            report.within("sizing.aspect", aspect, &ASPECT);
        }
        let look = &self.look;
        let styles = [
            ("base", Some(look.base)),
            ("hover", look.hover),
            ("selected", look.selected),
            ("focused", look.focused),
            ("pressed", look.pressed),
            ("disabled", look.disabled),
        ];
        for (state, style) in styles {
            if let Some(width) = style.and_then(|style| style.border_width) {
                report.within(&format!("look.{state}.border_width"), width, &BORDER_WIDTH);
            }
        }
        // The ring lies outside the `div`, where its own clip cuts it off.
        if look.focus_ring && self.overflow != Overflow::default() {
            report.problem(
                "look.focus_ring",
                "a div that clips or scrolls cannot show a focus ring",
            );
        }

        if self.overflow.scrolls() && self.key.is_none() {
            report.problem("key", "a scrolling div needs a key to keep its offset");
        }
        let scrolls_vertically = self.overflow.y.scrolls();
        if self.scrolled_by_search_field && !scrolls_vertically {
            report.problem(
                "scrolled_by_search_field",
                "only a div that scrolls vertically can be scrolled from the search field",
            );
        }
    }
}

// =========================================================
// Text and other leaves
// =========================================================

/// A text. It wraps unless `max_lines` limits it or `wrap` is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextProps {
    #[serde(default)]
    pub text: Block,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: TextSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub weight: Weight,
    #[serde(default, skip_serializing_if = "is_default")]
    pub family: Family,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color: Color,
    /// The colour while the nearest actionable above is in a state.
    #[serde(default, skip_serializing_if = "is_default")]
    pub color_in: States<Color>,
    /// The lines the text takes at most; the last one ends in an
    /// ellipsis. `None` lets it wrap as far as its box allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u16>,
    /// Whether the text breaks into lines at its box's width. A text that
    /// does not keeps each line whole, past the box if need be, for a
    /// parent that clips or scrolls it, such as a line of code.
    #[serde(default = "wraps", skip_serializing_if = "is_wrapping")]
    pub wrap: bool,
    /// Where the lines stand in the text's box.
    #[serde(default, skip_serializing_if = "is_default")]
    pub align: TextAlign,
    /// UTF-16 code unit offsets to highlight, such as the matches of the
    /// query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<u32>,
}

impl Default for TextProps {
    fn default() -> Self {
        Self {
            text: Block::default(),
            size: TextSize::default(),
            weight: Weight::default(),
            family: Family::default(),
            color: Color::default(),
            color_in: States::default(),
            max_lines: None,
            wrap: true,
            align: TextAlign::default(),
            highlights: Vec::new(),
        }
    }
}

fn wraps() -> bool {
    true
}

fn is_wrapping(wrap: &bool) -> bool {
    *wrap
}

impl PrimitiveProps for TextProps {
    const KIND: &'static str = "text";

    fn check(&self, report: &mut Report) {
        if self.max_lines == Some(0) {
            report.problem("max_lines", "a text takes at least one line");
        }
        let units = self.text.encode_utf16().count();
        if let Some(offset) = self
            .highlights
            .iter()
            .find(|offset| **offset as usize >= units)
        {
            report.problem(
                "highlights",
                format!("{offset} lies past the text's {units} UTF-16 code units"),
            );
        }
        // The renderer walks the offsets with one cursor beside the
        // characters, which takes them in order.
        if let Some(pair) = self.highlights.windows(2).find(|pair| pair[0] >= pair[1]) {
            report.problem(
                "highlights",
                format!(
                    "the offsets are strictly ascending, and {} follows {}",
                    pair[1], pair[0]
                ),
            );
        }
    }
}

/// A point in time, which the host writes out in the user's locale and
/// keeps current with its clock.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeProps {
    pub unix_seconds: i64,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: TimeStyle,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: TextSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub weight: Weight,
    #[serde(default, skip_serializing_if = "is_default")]
    pub family: Family,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color: Color,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color_in: States<Color>,
}

impl PrimitiveProps for TimeProps {
    const KIND: &'static str = "time";

    fn check(&self, _report: &mut Report) {}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconProps {
    pub icon: Icon,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: IconSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color: Color,
    #[serde(default, skip_serializing_if = "is_default")]
    pub color_in: States<Color>,
    /// What a screen reader says for the icon. Without one the icon is
    /// decorative and skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Line>,
}

impl PrimitiveProps for IconProps {
    const KIND: &'static str = "icon";

    fn check(&self, report: &mut Report) {
        if let Some(label) = &self.label {
            report.not_blank("label", label);
        }
        match &self.icon {
            // An emoji is drawn as text in the icon's box: one glyph.
            Icon::Emoji(emoji) => {
                let one_cluster = emoji.graphemes(true).nth(1).is_none();
                if emoji.trim().is_empty() || !one_cluster || clean_text(emoji) != *emoji {
                    report.problem(
                        "icon.emoji",
                        "an emoji is one grapheme cluster of clean text, not blank",
                    );
                }
            }
            // A name names a file of the bundled set, so it holds no path
            // and no case; one the set lacks draws the fallback glyph.
            Icon::Hero(name) => {
                let fit = (1..=MAX_HERO_ICON_NAME_BYTES).contains(&name.len())
                    && name
                        .bytes()
                        .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'));
                if !fit {
                    report.problem(
                        "icon.hero",
                        format!(
                            "a Heroicons name is 1 to {MAX_HERO_ICON_NAME_BYTES} characters of a-z, 0-9 and -"
                        ),
                    );
                }
            }
            Icon::Asset(_)
            | Icon::Favicon(_)
            | Icon::App(_)
            | Icon::Data(_)
            | Icon::Launchable(_) => {}
        }
    }
}

/// The longest Heroicons name an `icon` may carry, in bytes.
pub const MAX_HERO_ICON_NAME_BYTES: usize = 64;

/// An image filling its box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageProps {
    pub source: ImageSource,
    pub alt: Alt,
    #[serde(default, skip_serializing_if = "is_default")]
    pub fit: ImageFit,
}

/// Where an image's pixels come from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSource {
    /// A file of the gadget's package, by its path inside the package.
    Asset(String),
    /// Bytes the gadget sent under this key earlier in the session.
    Key(Key),
    /// A picture the gadget stored in its database as a blob, by the blob's
    /// key of 1 to 128 bytes. The gadget sends no bytes for it, and it may
    /// have up to 64 MiB. Store a changed picture under a new key, as the
    /// launcher goes on showing the old one while a view holds the key.
    Blob(String),
}

/// What a screen reader says for an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alt {
    Text(Line),
    /// The image adds nothing the text around it does not say, so a
    /// screen reader skips it.
    Decorative,
}

impl PrimitiveProps for ImageProps {
    const KIND: &'static str = "image";

    fn check(&self, report: &mut Report) {
        if let Alt::Text(text) = &self.alt {
            report.not_blank("alt.text", text);
        }
    }
}

/// Markdown, whose links are tab stops.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkdownProps {
    #[serde(default)]
    pub source: Block,
}

impl PrimitiveProps for MarkdownProps {
    const KIND: &'static str = "markdown";

    fn check(&self, _report: &mut Report) {}
}

// =========================================================
// Virtual collections
// =========================================================

// A gadget passes every row of a collection; the SDK cuts a long one to
// the excerpt the host asked for at its key path and sets `total` and
// `offset`, and the host asks for the other rows as the user scrolls.

/// The first row of a section, under its header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub title: Line,
    /// The index of the section's first row in the whole list.
    pub first: u32,
}

/// A list that draws only the rows in view. Every row is
/// `row_height` points high and every section header `section_height`,
/// so the host places each row without measuring.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VirtualListProps<N> {
    pub key: Key,
    /// What a screen reader names the list by.
    #[serde(default)]
    pub label: Line,
    pub row_height: f32,
    /// Needed once the list has sections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_height: Option<f32>,
    /// The rows of the whole list, of which `rows` holds the excerpt from
    /// `offset`.
    pub total: u32,
    /// The index of the first of `rows` in the whole list.
    #[serde(default, skip_serializing_if = "is_default")]
    pub offset: u32,
    /// The rows sent. Before the cut, every row of the list, built or as
    /// a source.
    #[serde(
        default = "RowSource::default",
        skip_serializing_if = "RowSource::is_empty"
    )]
    pub rows: RowSource<N>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    /// Drawn for every row the gadget has not sent yet.
    pub placeholder: N,
    /// The rows scroll sideways together instead of being cut at the
    /// list's edge, such as the lines of code that do not wrap. The list is
    /// as wide as the widest row it has drawn so far, as it does not draw
    /// the others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scroll_x: bool,
    /// The rows are lines to read, such as code, not items to choose: the
    /// list is never the stop that takes the search field's keys, it
    /// scrolls by pixels instead of by whole rows, and Ctrl+D and Ctrl+U
    /// scroll it from the field when no `div` of the view is marked
    /// `scrolled_by_search_field`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reading: bool,
    /// The list takes the search field's keys, as a tabgroup marked
    /// `active` does. Without a marked stop the first tabgroup, list or
    /// grid in tree order takes them. A list of lines to read is never
    /// marked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
}

impl<N> VirtualListProps<N> {
    /// How many points the whole list is high: its `total` rows and a
    /// header for every section. The host refuses a list higher than its
    /// scroll offset reaches.
    pub fn content_points(&self) -> f64 {
        let rows = f64::from(self.total);
        let headers = self.sections.len() as f64 * f64::from(self.section_height.unwrap_or(0.0));
        rows * f64::from(self.row_height) + headers
    }

    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> VirtualListProps<M> {
        VirtualListProps {
            key: self.key,
            label: self.label,
            row_height: self.row_height,
            section_height: self.section_height,
            total: self.total,
            offset: self.offset,
            rows: self
                .rows
                .into_rows()
                .into_iter()
                .map(&mut convert)
                .collect(),
            sections: self.sections,
            placeholder: convert(self.placeholder),
            scroll_x: self.scroll_x,
            reading: self.reading,
            active: self.active,
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> PrimitiveProps for VirtualListProps<N> {
    const KIND: &'static str = "virtual_list";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&self, report: &mut Report) {
        report.within("row_height", self.row_height, &ROW_HEIGHT);
        if let Some(height) = self.section_height {
            report.within("section_height", height, &ROW_HEIGHT);
        }
        let total = check_excerpt(report, self.total, self.offset, self.rows.len());
        check_sections(report, total, &self.sections, self.section_height);
        if self.active && self.reading {
            report.problem("active", "a list of lines to read is never the active stop");
        }
    }
}

/// A grid that draws only the rows of cells in view. The host fits as
/// many columns as cells of `min_cell_width` fit, shares the width evenly
/// between them and makes each cell `aspect` times as wide as high.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VirtualGridProps<N> {
    pub key: Key,
    #[serde(default)]
    pub label: Line,
    pub min_cell_width: f32,
    /// The cell's width over its height.
    pub aspect: f32,
    /// The cells of the whole grid, of which `cells` holds the excerpt
    /// from `offset`.
    pub total: u32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub offset: u32,
    /// The cells sent. Before the cut, every cell of the grid, built or
    /// as a source.
    #[serde(
        default = "RowSource::default",
        skip_serializing_if = "RowSource::is_empty"
    )]
    pub cells: RowSource<N>,
    pub placeholder: N,
    /// The grid takes the search field's keys, as a tabgroup marked
    /// `active` does. Without a marked stop the first tabgroup, list or
    /// grid in tree order takes them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
}

impl<N> VirtualGridProps<N> {
    /// How many points the whole grid is high at most. A grid fits
    /// `floor(width / min_cell_width)` columns, at least one, and shares the
    /// width between them, so a cell is narrower than twice the minimum in
    /// a pane of any width: its row is at most `2 * min_cell_width / aspect`
    /// high, and the grid has at most a row per cell, its `total`.
    pub fn content_points(&self) -> f64 {
        let cells = f64::from(self.total);
        cells * 2.0 * f64::from(self.min_cell_width) / f64::from(self.aspect)
    }

    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> VirtualGridProps<M> {
        VirtualGridProps {
            key: self.key,
            label: self.label,
            min_cell_width: self.min_cell_width,
            aspect: self.aspect,
            total: self.total,
            offset: self.offset,
            cells: self
                .cells
                .into_rows()
                .into_iter()
                .map(&mut convert)
                .collect(),
            placeholder: convert(self.placeholder),
            active: self.active,
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> PrimitiveProps for VirtualGridProps<N> {
    const KIND: &'static str = "virtual_grid";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&self, report: &mut Report) {
        report.within("min_cell_width", self.min_cell_width, &CELL_WIDTH);
        report.within("aspect", self.aspect, &ASPECT);
        check_excerpt(report, self.total, self.offset, self.cells.len());
    }
}

/// The excerpt of a virtual collection lies inside the whole. Returns the
/// rows of the whole.
fn check_excerpt(report: &mut Report, total: u32, offset: u32, sent: usize) -> u64 {
    let end = u64::from(offset) + sent as u64;
    let total = u64::from(total);
    if end > total {
        report.problem(
            "total",
            format!("the excerpt ends at {end}, past the {total} of the whole"),
        );
    }
    total
}

/// The sections of a list start in order inside the whole and have a
/// header height.
fn check_sections(
    report: &mut Report,
    total: u64,
    sections: &[Section],
    section_height: Option<f32>,
) {
    if !sections.is_empty() && section_height.is_none() {
        report.problem("section_height", "a collection with sections needs it");
    }
    let mut previous = None;
    for (index, section) in sections.iter().enumerate() {
        if u64::from(section.first) >= total.max(1) {
            report.problem(
                format!("sections[{index}].first"),
                format!("{} lies past the {total} of the whole", section.first),
            );
        }
        if previous.is_some_and(|previous| section.first <= previous) {
            report.problem(
                format!("sections[{index}].first"),
                "sections start in order, one per row at most",
            );
        }
        previous = Some(section.first);
    }
}

// =========================================================
// Interaction
// =========================================================

/// Makes its child one entry that can be selected and clicked, with its
/// actions in the slots. Moving the pointer over it in a tab group selects
/// it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionableProps<A, N> {
    pub key: Key,
    /// What a screen reader says for the entry.
    pub label: Line,
    #[serde(default = "Actions::new", skip_serializing_if = "Actions::is_empty")]
    pub actions: Actions<A>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// The text the launcher's search field shows in place of the user's
    /// query while this entry is selected, such as a history row's
    /// expression or an emoji's shortcode. It is display only: the view
    /// hears no `query-changed` until the user edits it, and then it hears
    /// the edited text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_preview: Option<Line>,
    pub child: N,
}

impl<A, N> ActionableProps<A, N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> ActionableProps<A, M> {
        ActionableProps {
            key: self.key,
            label: self.label,
            actions: self.actions,
            disabled: self.disabled,
            query_preview: self.query_preview,
            child: convert(self.child),
        }
    }
}

impl<A, N> PrimitiveProps for ActionableProps<A, N>
where
    A: Serialize + DeserializeOwned + Clone,
    N: Serialize + DeserializeOwned + Clone,
{
    const KIND: &'static str = "actionable";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&self, report: &mut Report) {
        report.not_blank("key", &self.key);
        report.not_blank("label", &self.label);
        // An empty preview would blank the search field.
        if let Some(preview) = &self.query_preview {
            report.not_blank("query_preview", preview);
        }
    }
}

/// Groups the actionables inside its child into one tab stop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabgroupProps<N> {
    /// Keeps the group's selection from tree to tree.
    pub key: Key,
    /// The group takes the search field's keys, as a list or grid marked
    /// `active` does. Without a marked stop the first tabgroup, list or
    /// grid in tree order takes them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    /// The key of the member the group selects when it first appears, and
    /// again when the host starts its selection over, such as after a
    /// query change. Without it the first member in tree order. The host
    /// refuses a key that names no member of the group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<Key>,
    pub child: N,
}

impl<N> TabgroupProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> TabgroupProps<M> {
        TabgroupProps {
            key: self.key,
            active: self.active,
            initial: self.initial,
            child: convert(self.child),
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> PrimitiveProps for TabgroupProps<N> {
    const KIND: &'static str = "tabgroup";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&self, report: &mut Report) {
        report.not_blank("key", &self.key);
    }
}

/// A modal dialog over the view. The host draws the scrim and the frame,
/// keeps the focus inside, and on Escape closes it and sends `dismiss`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayProps<A, N> {
    /// What a screen reader names the dialog by.
    pub label: Line,
    #[serde(default = "no_command", skip_serializing_if = "Option::is_none")]
    pub dismiss: Option<A>,
    pub child: N,
}

fn no_command<A>() -> Option<A> {
    None
}

impl<A, N> OverlayProps<A, N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> OverlayProps<A, M> {
        OverlayProps {
            label: self.label,
            dismiss: self.dismiss,
            child: convert(self.child),
        }
    }
}

impl<A, N> PrimitiveProps for OverlayProps<A, N>
where
    A: Serialize + DeserializeOwned + Clone,
    N: Serialize + DeserializeOwned + Clone,
{
    const KIND: &'static str = "overlay";

    fn check(&self, report: &mut Report) {
        report.not_blank("label", &self.label);
    }
}

/// Animates its child. Under the system's Reduce Motion setting the host
/// draws the child still.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimateProps<N> {
    pub animation: Animation,
    pub child: N,
}

impl<N> AnimateProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> AnimateProps<M> {
        AnimateProps {
            animation: self.animation,
            child: convert(self.child),
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> PrimitiveProps for AnimateProps<N> {
    const KIND: &'static str = "animate";

    fn check(&self, _report: &mut Report) {}
}
