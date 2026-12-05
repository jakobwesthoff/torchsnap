// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sizes an inline view is laid out with. The launcher measures the
//! real height of a wrapped text; this table gives the model a height
//! for content whose lines are known (`max_lines`, or one line), so
//! authors and tests can check a view without a window.

use crate::geometry::CollectionLayout;
use crate::node::{Axis, Content, EmptyNode, IconSize, Kind, Node, TextStyle};
use crate::valid::{ValidKind, ValidNode};

/// The inline frame never shrinks below this many points.
pub const INLINE_MIN_HEIGHT: f32 = 56.0;
/// The inline frame never grows beyond this many points. Content that
/// is taller is clipped.
pub const INLINE_MAX_HEIGHT: f32 = 140.0;

/// The height of a view's area on a tall work area: 8 rows of 56 points. A
/// small work area gives less. Authors' checks measure against it; the host
/// lays the real view out.
pub const AREA_ESTIMATE: f32 = 448.0;

/// The height of one row of a view's list.
pub const ROW_HEIGHT: f32 = 56.0;
/// The height of a section's title row in a view's list.
pub const SECTION_HEADER_HEIGHT: f32 = 28.0;
/// The room a grid keeps free on its left and on its right.
pub const GRID_INSET: f32 = 12.0;

/// The height an image is counted with: the content room of the tallest
/// inline frame, which an image's box fills at most. Elsewhere the box is
/// four by three of the width it stands in, at most the view's area,
/// which an estimate without the width does not know.
const IMAGE_HEIGHT: f32 = INLINE_MAX_HEIGHT - 2.0 * HOST.frame_padding_y;

/// Line heights and fixed sizes in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMetrics {
    pub text_display: f32,
    pub text_title: f32,
    pub text_body: f32,
    pub text_mono: f32,
    pub text_caption: f32,
    pub icon_small: f32,
    pub icon_regular: f32,
    pub badge: f32,
    pub fact_row: f32,
    pub progress_label: f32,
    pub progress_bar: f32,
    pub progress_gap: f32,
    pub divider: f32,
    /// A group's title line and the gap below it.
    pub group_title: f32,
    /// A group's border, on each side.
    pub group_border: f32,
    /// The hairline between two children of a group.
    pub group_hairline: f32,
    /// Room above and below the content inside the frame.
    pub frame_padding_y: f32,
}

/// The numbers the launcher draws with. A test in the app pins them to
/// the theme's metrics.
pub const HOST: LayoutMetrics = LayoutMetrics {
    text_display: 36.0,
    text_title: 24.0,
    text_body: 20.0,
    text_mono: 20.0,
    text_caption: 16.0,
    icon_small: 16.0,
    icon_regular: 20.0,
    badge: 20.0,
    fact_row: 20.0,
    progress_label: 16.0,
    progress_bar: 4.0,
    progress_gap: 4.0,
    divider: 1.0,
    group_title: 22.0,
    group_border: 1.0,
    group_hairline: 1.0,
    frame_padding_y: 12.0,
};

impl LayoutMetrics {
    pub fn line_height(&self, style: TextStyle) -> f32 {
        match style {
            TextStyle::Display => self.text_display,
            TextStyle::Title => self.text_title,
            TextStyle::Body => self.text_body,
            TextStyle::Mono => self.text_mono,
            TextStyle::Caption => self.text_caption,
        }
    }
}

/// The height of `node` in points, counting a text as `max_lines` lines
/// or one line. An estimate: a text that wraps is taller on screen.
pub fn estimate_height<M>(node: &Node<M>, metrics: &LayoutMetrics) -> f32 {
    match node.kind() {
        Kind::Stack(stack) => {
            let heights = stack
                .children
                .iter()
                .map(|child| estimate_height(child, metrics));
            match stack.axis {
                Axis::Vertical => {
                    let gaps = stack.children.len().saturating_sub(1) as f32;
                    heights.sum::<f32>() + gaps * stack.gap.points()
                }
                Axis::Horizontal => heights.fold(0.0, f32::max),
            }
        }
        Kind::Group(group) => group_height(
            group
                .children
                .iter()
                .map(|child| estimate_height(child, metrics)),
            metrics,
        ),
        Kind::Divider => metrics.divider,
        Kind::Spacer => 0.0,
        Kind::Text(text) => {
            text.max_lines.unwrap_or(1).max(1) as f32 * metrics.line_height(text.style)
        }
        Kind::Icon(icon) => match icon.size {
            IconSize::Small => metrics.icon_small,
            IconSize::Regular => metrics.icon_regular,
        },
        Kind::Badge(_) => metrics.badge,
        Kind::Facts(facts) => facts.facts.len() as f32 * metrics.fact_row,
        Kind::Progress(_) => metrics.progress_label + metrics.progress_gap + metrics.progress_bar,
        Kind::Time(_) => metrics.text_body,
        Kind::Inline(inline) => frame_height(inline.content()),
        Kind::Collection(collection) => match &collection.empty {
            Some(empty) if collection.items.is_empty() => empty_height(empty, metrics),
            _ => {
                collection.items.len() as f32 * item_height(collection.layout)
                    + collection.sections.len() as f32 * SECTION_HEADER_HEIGHT
            }
        },
        Kind::Empty(empty) => empty_height(empty, metrics),
        Kind::Status(_) => metrics.text_caption,
        Kind::Split(split) => {
            estimate_height(&split.first, metrics).max(estimate_height(&split.second, metrics))
        }
        Kind::Detail(detail) => detail
            .content
            .as_ref()
            .map_or(0.0, |content| estimate_height(content, metrics)),
        Kind::Scroll(scroll) => estimate_height(&scroll.child, metrics),
        Kind::Code(code) => code.text.lines().count().max(1) as f32 * metrics.text_mono,
        Kind::Markdown(markdown) => {
            markdown.source.lines().count().max(1) as f32 * metrics.text_body
        }
        Kind::Image(_) => IMAGE_HEIGHT,
    }
}

/// The height of one item: its row, or for a grid a cell of the class's
/// narrowest width, as if each cell stood on a row of its own.
fn item_height(layout: CollectionLayout) -> f32 {
    match layout {
        CollectionLayout::Rows(size) => size.points(),
        CollectionLayout::Grid(size, aspect) => aspect.height_for(size.min_width()),
    }
}

/// An empty state: its icon, its title and its description, each on a
/// line of its own.
fn empty_height(empty: &EmptyNode, metrics: &LayoutMetrics) -> f32 {
    let icon = if empty.icon.is_some() {
        metrics.icon_regular
    } else {
        0.0
    };
    let description = if empty.description.is_some() {
        metrics.text_body
    } else {
        0.0
    };
    icon + metrics.text_title + description
}

/// The estimated frame height of an inline's content: the content plus
/// the frame's padding, kept between the minimum and the maximum.
pub fn frame_height(content: &Content) -> f32 {
    let height = estimate_height(content, &HOST) + 2.0 * HOST.frame_padding_y;
    height.clamp(INLINE_MIN_HEIGHT, INLINE_MAX_HEIGHT)
}

/// A group of children `heights` tall: its title, its border and the
/// hairlines between the children.
fn group_height(heights: impl Iterator<Item = f32>, metrics: &LayoutMetrics) -> f32 {
    let (count, sum) = heights.fold((0usize, 0.0), |(count, sum), height| {
        (count + 1, sum + height)
    });
    metrics.group_title
        + 2.0 * metrics.group_border
        + sum
        + count.saturating_sub(1) as f32 * metrics.group_hairline
}

/// [`estimate_height`] for a node that passed the validator. The two
/// follow the same rules; a test keeps them equal.
pub fn estimate_valid_height<I>(node: &ValidNode<I>, metrics: &LayoutMetrics) -> f32 {
    match &node.kind {
        ValidKind::Stack {
            axis,
            gap,
            children,
            ..
        } => {
            let heights = children
                .iter()
                .map(|child| estimate_valid_height(child, metrics));
            match axis {
                Axis::Vertical => {
                    let gaps = children.len().saturating_sub(1) as f32;
                    heights.sum::<f32>() + gaps * gap.points()
                }
                Axis::Horizontal => heights.fold(0.0, f32::max),
            }
        }
        ValidKind::Group { children, .. } => group_height(
            children
                .iter()
                .map(|child| estimate_valid_height(child, metrics)),
            metrics,
        ),
        ValidKind::Divider => metrics.divider,
        ValidKind::Spacer => 0.0,
        ValidKind::Text {
            style, max_lines, ..
        } => max_lines.unwrap_or(1).max(1) as f32 * metrics.line_height(*style),
        ValidKind::Icon { size, .. } => match size {
            IconSize::Small => metrics.icon_small,
            IconSize::Regular => metrics.icon_regular,
        },
        ValidKind::Badge { .. } => metrics.badge,
        ValidKind::Facts { facts } => facts.len() as f32 * metrics.fact_row,
        ValidKind::Progress { .. } => {
            metrics.progress_label + metrics.progress_gap + metrics.progress_bar
        }
        ValidKind::Time { .. } => metrics.text_body,
        ValidKind::Empty {
            icon, description, ..
        } => {
            let icon = if icon.is_some() {
                metrics.icon_regular
            } else {
                0.0
            };
            let description = if description.is_some() {
                metrics.text_body
            } else {
                0.0
            };
            icon + metrics.text_title + description
        }
        ValidKind::Status { .. } => metrics.text_caption,
        ValidKind::Scroll { child } => estimate_valid_height(child, metrics),
        ValidKind::Code { text, .. } => text.lines().count().max(1) as f32 * metrics.text_mono,
        ValidKind::Markdown { source } => source.lines().count().max(1) as f32 * metrics.text_body,
        ValidKind::Image { .. } => IMAGE_HEIGHT,
    }
}

/// What a room does to an inline's content, by the layout estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// The content and the frame's padding.
    pub natural: f32,
    /// The height the frame takes: `natural` kept between the minimum
    /// and the height given.
    pub frame: f32,
    /// Points of content clipped at the bottom.
    pub cut: f32,
    /// Points added to reach the minimum height.
    pub padded: f32,
}

/// Report what `height` points of height do to `content`. The estimate
/// counts a text as `max_lines` lines or one; text that wraps is taller
/// on screen, so this is an author's rough check, not the host's height.
pub fn fit(content: &Content, height: f32) -> Fit {
    let natural = estimate_height(content, &HOST) + 2.0 * HOST.frame_padding_y;
    let frame = natural.min(height).max(INLINE_MIN_HEIGHT);
    Fit {
        natural,
        frame,
        cut: (natural - frame).max(0.0),
        padded: (INLINE_MIN_HEIGHT - natural).max(0.0),
    }
}
