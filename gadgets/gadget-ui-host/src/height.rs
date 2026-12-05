// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The layout estimate of a tree that passed the validator.

use torchsnap_gadget_ui::layout::{IMAGE_HEIGHT, LayoutMetrics, group_height};
use torchsnap_gadget_ui::model::{Axis, IconSize};

use crate::valid::{ValidKind, ValidNode};

/// [`torchsnap_gadget_ui::layout::estimate_height`] for a node that passed the validator. The two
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
            // `Axis` is `non_exhaustive` for authors, so a variant added
            // later is stacked like a vertical one until it gets a rule here.
            match axis {
                Axis::Horizontal => heights.fold(0.0, f32::max),
                _ => {
                    let gaps = children.len().saturating_sub(1) as f32;
                    heights.sum::<f32>() + gaps * gap.points()
                }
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
            // A size added later counts as the regular one until it gets
            // a rule here.
            _ => metrics.icon_regular,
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
