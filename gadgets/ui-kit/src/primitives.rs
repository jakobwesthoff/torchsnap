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

use crate::check::{
    CELL_ASPECT, CELL_WIDTH, DEFAULT_SECTION_HEIGHT, GRID_TRACKS, ROW_HEIGHT, Report,
};
use crate::tokens::{
    Align, Animation, Axis, Display, Family, IconSize, ImageFit, Justify, Look, Overflow,
    OverflowMode, States, TextSize, TimeStyle, Tone, Weight,
};
use crate::{Actions, Dimensions, Edges, Icon, Key, Size, Space, is_default};

/// What every props type is: a wire type with a name, maybe a key, and a
/// check of the values its type cannot rule out.
pub trait Primitive: Serialize + DeserializeOwned + Clone {
    /// The primitive's name on the wire, such as "div".
    const KIND: &'static str;

    /// The key, when the primitive has one.
    fn key(&self) -> Option<&Key> {
        None
    }

    /// Reports every value outside its bounds and puts it back inside
    /// them. The nodes the props hold are not checked here: each is a
    /// primitive of its own.
    fn check(&mut self, report: &mut Report);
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
    /// `div`. At most one per view; only a scrolling `div` takes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scroll_from_field: bool,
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
            scroll_from_field: false,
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
            scroll_from_field: self.scroll_from_field,
            children: self.children.into_iter().map(&mut convert).collect(),
        }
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
    #[serde(default, skip_serializing_if = "is_default")]
    pub gap: Space,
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

impl<N: Serialize + DeserializeOwned + Clone> Primitive for DivProps<N> {
    const KIND: &'static str = "div";

    fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    fn check(&mut self, report: &mut Report) {
        let layout = &mut self.layout;
        if let Display::Grid(grid) = &mut layout.display {
            report.within_count("layout.display.grid.count", &mut grid.count, &GRID_TRACKS);
        }
        report.space("layout.gap", &mut layout.gap);
        let padding = &mut layout.padding;
        for (side, space) in [
            ("top", &mut padding.top),
            ("right", &mut padding.right),
            ("bottom", &mut padding.bottom),
            ("left", &mut padding.left),
        ] {
            report.space(&format!("layout.padding.{side}"), space);
        }

        let sizing = &mut self.sizing;
        report.factor("sizing.grow", &mut sizing.grow, 0.0);
        report.factor("sizing.shrink", &mut sizing.shrink, 1.0);
        report.size("sizing.basis", &mut sizing.basis);
        for (name, dimensions) in [
            ("size", &mut sizing.size),
            ("min", &mut sizing.min),
            ("max", &mut sizing.max),
        ] {
            report.size(&format!("sizing.{name}.width"), &mut dimensions.width);
            report.size(&format!("sizing.{name}.height"), &mut dimensions.height);
        }
        report.within_count("sizing.span", &mut sizing.span, &GRID_TRACKS);
        if let Some(start) = &mut sizing.start {
            // A line lies between two tracks, so there is one more line
            // than there can be tracks.
            report.within_count("sizing.start", start, &(1..=GRID_TRACKS.end() + 1));
        }

        // A scrolling div without a key still scrolls; only its offset is
        // not kept from tree to tree, so the problem has no repair.
        if self.overflow.scrolls() && self.key.is_none() {
            report.problem("key", "a scrolling div needs a key to keep its offset");
        }
        let scrolls_vertically = self.overflow.y == OverflowMode::Scroll;
        if self.scroll_from_field && !scrolls_vertically {
            report.problem(
                "scroll_from_field",
                "only a div that scrolls vertically can be scrolled from the search field; ignored",
            );
            self.scroll_from_field = false;
        }
    }
}

// =========================================================
// Text and other leaves
// =========================================================

/// A text. It wraps unless `max_lines` limits it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextProps {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: TextSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub weight: Weight,
    #[serde(default, skip_serializing_if = "is_default")]
    pub family: Family,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: Tone,
    /// The tone while the nearest actionable above is in a state.
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone_in: States<Tone>,
    /// The lines the text takes at most; the last one ends in an
    /// ellipsis. `None` lets it wrap as far as its box allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u16>,
    /// UTF-16 code unit offsets to highlight, such as the matches of the
    /// query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<u32>,
}

impl Primitive for TextProps {
    const KIND: &'static str = "text";

    fn check(&mut self, report: &mut Report) {
        if self.max_lines == Some(0) {
            report.problem("max_lines", "a text takes at least one line, 1 is used");
            self.max_lines = Some(1);
        }
        let units = self.text.encode_utf16().count();
        let before = self.highlights.len();
        self.highlights.retain(|offset| (*offset as usize) < units);
        if self.highlights.len() < before {
            report.problem(
                "highlights",
                format!(
                    "{} offsets lie past the text's {units} UTF-16 code units and are dropped",
                    before - self.highlights.len()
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
    pub tone: Tone,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone_in: States<Tone>,
}

impl Primitive for TimeProps {
    const KIND: &'static str = "time";

    fn check(&mut self, _report: &mut Report) {}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconProps {
    pub icon: Icon,
    #[serde(default, skip_serializing_if = "is_default")]
    pub size: IconSize,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone: Tone,
    #[serde(default, skip_serializing_if = "is_default")]
    pub tone_in: States<Tone>,
    /// What a screen reader says for the icon. Without one the icon is
    /// decorative and skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Primitive for IconProps {
    const KIND: &'static str = "icon";

    fn check(&mut self, report: &mut Report) {
        if let Some(label) = &self.label {
            report.not_blank("label", label);
        }
    }
}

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSource {
    /// A file of the gadget's package, by its path inside the package.
    Asset(String),
    /// Bytes the gadget sent under this key earlier in the session.
    Key(Key),
}

/// What a screen reader says for an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alt {
    Text(String),
    /// The image adds nothing the text around it does not say, so a
    /// screen reader skips it.
    Decorative,
}

impl Primitive for ImageProps {
    const KIND: &'static str = "image";

    fn check(&mut self, report: &mut Report) {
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
    pub source: String,
}

impl Primitive for MarkdownProps {
    const KIND: &'static str = "markdown";

    fn check(&mut self, _report: &mut Report) {}
}

// =========================================================
// Virtual collections
// =========================================================

// TODO: the selection, matcher and loading fields of API 0.11's window
// requests (`initial`, `selected_index`, `matcher`, `loading` and the
// rest of `CollectionNode`) join the two collections when the host asks
// for windows of primitive rows, in step 1.4 and 1.6 of the plan.

/// The first row of a section, under its header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub title: String,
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
    pub label: String,
    pub row_height: f32,
    /// Needed once the list has sections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_height: Option<f32>,
    /// The rows of the whole list. A list sent whole leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    /// The index of the first of `rows` in the whole list.
    #[serde(default, skip_serializing_if = "is_default")]
    pub offset: u32,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<N>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    /// Drawn for every row the gadget has not sent yet.
    pub placeholder: N,
}

impl<N> VirtualListProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> VirtualListProps<M> {
        VirtualListProps {
            key: self.key,
            label: self.label,
            row_height: self.row_height,
            section_height: self.section_height,
            total: self.total,
            offset: self.offset,
            rows: self.rows.into_iter().map(&mut convert).collect(),
            sections: self.sections,
            placeholder: convert(self.placeholder),
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> Primitive for VirtualListProps<N> {
    const KIND: &'static str = "virtual_list";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&mut self, report: &mut Report) {
        report.within("row_height", &mut self.row_height, &ROW_HEIGHT);
        if let Some(height) = &mut self.section_height {
            report.within("section_height", height, &ROW_HEIGHT);
        }
        let sent = self.rows.len();
        check_window(
            report,
            &mut self.total,
            &mut self.offset,
            sent,
            &mut self.sections,
            &mut self.section_height,
        );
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
    pub label: String,
    pub min_cell_width: f32,
    /// The cell's width over its height.
    pub aspect: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub offset: u32,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<N>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    pub placeholder: N,
}

impl<N> VirtualGridProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> VirtualGridProps<M> {
        VirtualGridProps {
            key: self.key,
            label: self.label,
            min_cell_width: self.min_cell_width,
            aspect: self.aspect,
            section_height: self.section_height,
            total: self.total,
            offset: self.offset,
            cells: self.cells.into_iter().map(&mut convert).collect(),
            sections: self.sections,
            placeholder: convert(self.placeholder),
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> Primitive for VirtualGridProps<N> {
    const KIND: &'static str = "virtual_grid";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&mut self, report: &mut Report) {
        report.within("min_cell_width", &mut self.min_cell_width, &CELL_WIDTH);
        report.within("aspect", &mut self.aspect, &CELL_ASPECT);
        if let Some(height) = &mut self.section_height {
            report.within("section_height", height, &ROW_HEIGHT);
        }
        let sent = self.cells.len();
        check_window(
            report,
            &mut self.total,
            &mut self.offset,
            sent,
            &mut self.sections,
            &mut self.section_height,
        );
    }
}

/// The window of a virtual collection lies inside the whole, and its
/// sections start in order inside the whole and have a header height.
/// What does not fit is repaired: the whole grows to the window, a
/// section out of order or past the end is dropped, a missing header
/// height takes [`DEFAULT_SECTION_HEIGHT`].
fn check_window(
    report: &mut Report,
    total: &mut Option<u32>,
    offset: &mut u32,
    sent: usize,
    sections: &mut Vec<Section>,
    section_height: &mut Option<f32>,
) {
    if total.is_none() && *offset != 0 {
        report.problem("offset", "a collection sent whole starts at 0, 0 is used");
        *offset = 0;
    }
    let end = u64::from(*offset) + sent as u64;
    let whole = match *total {
        Some(whole) => u64::from(whole),
        None => end,
    };
    let whole = if end > whole {
        report.problem(
            "total",
            format!("the window ends at {end}, past the {whole} of the whole; {end} is used"),
        );
        *total = Some(u32::try_from(end).unwrap_or(u32::MAX));
        end
    } else {
        whole
    };
    let mut previous = None;
    let mut index = 0;
    sections.retain(|section| {
        let at = index;
        index += 1;
        let past = u64::from(section.first) >= whole.max(1);
        let back = previous.is_some_and(|previous| section.first <= previous);
        if past || back {
            let reason = if past {
                format!(
                    "{} lies past the {whole} of the whole; dropped",
                    section.first
                )
            } else {
                "sections start in order, one per row at most; dropped".to_owned()
            };
            report.problem(format!("sections[{at}].first"), reason);
            return false;
        }
        previous = Some(section.first);
        true
    });
    if !sections.is_empty() && section_height.is_none() {
        report.problem(
            "section_height",
            format!("a collection with sections needs it, {DEFAULT_SECTION_HEIGHT} is used"),
        );
        *section_height = Some(DEFAULT_SECTION_HEIGHT);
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
    pub label: String,
    #[serde(default = "Actions::new", skip_serializing_if = "Actions::is_empty")]
    pub actions: Actions<A>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    pub child: N,
}

impl<A, N> ActionableProps<A, N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> ActionableProps<A, M> {
        ActionableProps {
            key: self.key,
            label: self.label,
            actions: self.actions,
            disabled: self.disabled,
            child: convert(self.child),
        }
    }
}

impl<A, N> Primitive for ActionableProps<A, N>
where
    A: Serialize + DeserializeOwned + Clone,
    N: Serialize + DeserializeOwned + Clone,
{
    const KIND: &'static str = "actionable";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&mut self, report: &mut Report) {
        report.not_blank("key", &self.key);
        report.not_blank("label", &self.label);
    }
}

/// Groups the actionables inside its child into one tab stop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabgroupProps<N> {
    /// Keeps the group's selection from tree to tree.
    pub key: Key,
    /// The group that takes the search field's arrows. Without one the
    /// first group in tree order does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    pub child: N,
}

impl<N> TabgroupProps<N> {
    pub fn map_nodes<M>(self, mut convert: impl FnMut(N) -> M) -> TabgroupProps<M> {
        TabgroupProps {
            key: self.key,
            active: self.active,
            child: convert(self.child),
        }
    }
}

impl<N: Serialize + DeserializeOwned + Clone> Primitive for TabgroupProps<N> {
    const KIND: &'static str = "tabgroup";

    fn key(&self) -> Option<&Key> {
        Some(&self.key)
    }

    fn check(&mut self, report: &mut Report) {
        report.not_blank("key", &self.key);
    }
}

/// A modal dialog over the view. The host draws the scrim and the frame,
/// keeps the focus inside, and on Escape closes it and sends `dismiss`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayProps<A, N> {
    /// What a screen reader names the dialog by.
    pub label: String,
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

impl<A, N> Primitive for OverlayProps<A, N>
where
    A: Serialize + DeserializeOwned + Clone,
    N: Serialize + DeserializeOwned + Clone,
{
    const KIND: &'static str = "overlay";

    fn check(&mut self, report: &mut Report) {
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

impl<N: Serialize + DeserializeOwned + Clone> Primitive for AnimateProps<N> {
    const KIND: &'static str = "animate";

    fn check(&mut self, _report: &mut Report) {}
}
