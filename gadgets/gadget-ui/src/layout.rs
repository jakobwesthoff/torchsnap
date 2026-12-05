// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sizes an inline view is laid out with. The launcher measures the
//! real height of a wrapped text; this table gives the model a height
//! for content whose lines are known (`max_lines`, or one line), so
//! authors and tests can check a view without a window.

use crate::node::{Axis, Content, FactValue, Kind, Node, TextStyle};

/// The inline frame never shrinks below this many points.
pub const INLINE_MIN_HEIGHT: f32 = 56.0;
/// The inline frame never grows beyond this many points. Content that
/// is taller is clipped.
pub const INLINE_MAX_HEIGHT: f32 = 140.0;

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
        Kind::Divider => metrics.divider,
        Kind::Spacer => 0.0,
        Kind::Text(text) => {
            text.max_lines.unwrap_or(1).max(1) as f32 * metrics.line_height(text.style)
        }
        Kind::Icon(icon) => match icon.size {
            crate::node::IconSize::Small => metrics.icon_small,
            crate::node::IconSize::Regular => metrics.icon_regular,
        },
        Kind::Badge(_) => metrics.badge,
        Kind::Facts(facts) => facts
            .facts
            .iter()
            .map(|(_, value)| match value {
                FactValue::Text(_) | FactValue::Time { .. } => metrics.fact_row,
            })
            .sum(),
        Kind::Progress(_) => metrics.progress_label + metrics.progress_gap + metrics.progress_bar,
        Kind::Time(_) => metrics.text_body,
    }
}

/// The estimated frame height of an inline's content: the content plus
/// the frame's padding, kept between the minimum and the maximum.
pub fn frame_height(content: &Content) -> f32 {
    let height = estimate_height(content, &HOST) + 2.0 * HOST.frame_padding_y;
    height.clamp(INLINE_MIN_HEIGHT, INLINE_MAX_HEIGHT)
}
