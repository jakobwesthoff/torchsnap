// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The corners a rounded `div` hands to the children that reach them.
//!
//! GPUI clips a rounded box's content with a rectangle, so a child that
//! fills the box at a corner, such as a selected row with its fill and
//! accent bar, paints square over the curve. The renderer rounds that
//! child's own corners instead: the `div` hands its inner curve to its
//! first and last child, and a child that is a rounded `div` itself hands
//! it on to its own.
//!
//! The curve a child needs is the box's radius less its border, since the
//! child sits inside the border. A corner is handed only when the child
//! really stands in it: the `div` is a flex line that does not wrap and
//! stretches its children, nothing pads the corner, and the child fills
//! the box across the axis. Free room along the axis (a justify other
//! than start, a box taller than its children) is not known before
//! layout, so a child that ends short of the box still gets the corners
//! of the box's end.

use gpui::{Corners, Pixels, Styled, px};
use torchsnap_ui_kit::primitives::Layout;
use torchsnap_ui_kit::tokens::{Align, Animation, Axis, Color, Display, Radius, Style};
use torchsnap_ui_kit::{Primitive, Size, Space};

use super::style::BORDER_WIDTH;
use crate::theme::Metrics;

/// What a `div` hands to its children: the inner curve of each corner and
/// the axis that tells which child stands in which corner. The default
/// hands nothing, as a `div` that scrolls does.
#[derive(Debug, Clone, Default)]
pub(super) struct Handed {
    axis: Axis,
    inner: Corners<Pixels>,
}

impl Handed {
    /// What a `div` laid out by `layout`, drawn with `style`, hands on
    /// when `inherited` are the corners it received itself.
    ///
    /// Per corner the larger of the `div`'s own radius and the inherited
    /// one wins: arcs that touch the same two sides nest, so the child
    /// stays inside the curve that clips it and a rounder child keeps its
    /// look. The border of the two sides at the corner comes off.
    ///
    /// A `full` radius counts as 0, as its size is known only after
    /// layout.
    pub(super) fn of_div(
        layout: &Layout,
        style: &Style,
        inherited: &Corners<Pixels>,
        metrics: &Metrics,
    ) -> Self {
        // A grid places its children by span and start, so which one
        // stands in a corner is not known here. Wrapped lines and
        // children that do not stretch leave the corners to nothing in
        // particular.
        let fixed_corners =
            layout.display == Display::Flex && !layout.wrap && layout.align == Align::Stretch;
        if !fixed_corners {
            return Self::default();
        }

        let own = style
            .radius
            .and_then(|radius| metrics.radius(radius))
            .map_or(0.0, f32::from);
        // A side with a border token has its room even when the token is
        // `clear`.
        let width = style.border_width.unwrap_or(BORDER_WIDTH);
        let border = |token: Option<Color>| if token.is_some() { width } else { 0.0 };
        let (top, right, bottom, left) = (
            border(style.border.top),
            border(style.border.right),
            border(style.border.bottom),
            border(style.border.left),
        );
        let padding = layout.padding;
        let unpadded = |sides: [Space; 2]| sides.into_iter().all(is_zero);

        // GPUI draws an inner curve with unequal border widths as an
        // ellipse. The radius less the wider side is a circle that fits
        // inside it.
        let inner = |inherited: Pixels, borders: [f32; 2], paddings: [Space; 2]| {
            if !unpadded(paddings) {
                return px(0.0);
            }
            let radius = own.max(f32::from(inherited));
            px((radius - borders[0].max(borders[1])).max(0.0))
        };
        Self {
            axis: layout.axis,
            inner: Corners {
                top_left: inner(inherited.top_left, [top, left], [padding.top, padding.left]),
                top_right: inner(
                    inherited.top_right,
                    [top, right],
                    [padding.top, padding.right],
                ),
                bottom_right: inner(
                    inherited.bottom_right,
                    [bottom, right],
                    [padding.bottom, padding.right],
                ),
                bottom_left: inner(
                    inherited.bottom_left,
                    [bottom, left],
                    [padding.bottom, padding.left],
                ),
            },
        }
    }

    /// The corners of the child at `position` of `count`: the first and
    /// the last child of the axis take the corners at their end, a lone
    /// child all four, a middle child none. A child that does not fill
    /// the box across the axis stands in no corner.
    pub(super) fn for_child<A>(
        &self,
        child: &Primitive<A>,
        position: usize,
        count: usize,
    ) -> Corners<Pixels> {
        if !fills_across(child, self.axis) {
            return Corners::default();
        }
        let (first, last) = (position == 0, position + 1 == count);
        let (top_left, top_right, bottom_right, bottom_left) = match self.axis {
            Axis::Vertical => (first, first, last, last),
            Axis::Horizontal => (first, last, last, first),
        };
        let at = |stands_there: bool, corner: Pixels| if stands_there { corner } else { px(0.0) };
        Corners {
            top_left: at(top_left, self.inner.top_left),
            top_right: at(top_right, self.inner.top_right),
            bottom_right: at(bottom_right, self.inner.bottom_right),
            bottom_left: at(bottom_left, self.inner.bottom_left),
        }
    }
}

fn is_zero(space: Space) -> bool {
    match space {
        Space::Points(amount) | Space::Fraction(amount) => amount == 0.0,
    }
}

/// Whether `child` spans the box across `axis`, so its corners at the
/// ends of the axis are the box's own.
///
/// A `div` does when neither its size nor its maximum across the axis
/// limits it. An actionable, a tabgroup and a pulse draw as their child,
/// and an image fills its box. Text, time, icon and markdown have no fill
/// at the edge. A list or grid places its rows absolutely and scrolls
/// them, a slide moves its child, a spin turns an icon and an overlay is
/// out of the flow.
fn fills_across<A>(child: &Primitive<A>, axis: Axis) -> bool {
    let unlimited = |size: Size| match size {
        Size::Auto => true,
        Size::Fraction(share) => share >= 1.0,
        Size::Points(_) => false,
    };
    match child {
        Primitive::Div(props) => {
            let sizing = &props.sizing;
            let (size, max) = match axis {
                Axis::Vertical => (sizing.size.width, sizing.max.width),
                Axis::Horizontal => (sizing.size.height, sizing.max.height),
            };
            unlimited(size) && unlimited(max)
        }
        Primitive::Actionable(props) => fills_across(&props.child, axis),
        Primitive::Tabgroup(props) => fills_across(&props.child, axis),
        Primitive::Animate(props) if props.animation == Animation::Pulse => {
            fills_across(&props.child, axis)
        }
        Primitive::Image(_) => true,
        _ => false,
    }
}

/// `element` with the corners it stands in rounded to `inherited`, or to
/// its own `radius` where that is larger. Shared by `div` and `image`.
///
/// A box with no inherited corner is left as it is, and so is a `full`
/// radius, which has no size to compare before layout.
pub(super) fn round<E: Styled>(
    element: E,
    radius: Option<Radius>,
    inherited: &Corners<Pixels>,
    metrics: &Metrics,
) -> E {
    if radius == Some(Radius::Full) {
        return element;
    }
    let own = radius
        .and_then(|radius| metrics.radius(radius))
        .map_or(0.0, f32::from);
    let rounded = |corner: Pixels| {
        let corner = f32::from(corner);
        (corner > 0.0).then(|| px(own.max(corner)))
    };
    let mut element = element;
    if let Some(corner) = rounded(inherited.top_left) {
        element = element.rounded_tl(corner);
    }
    if let Some(corner) = rounded(inherited.top_right) {
        element = element.rounded_tr(corner);
    }
    if let Some(corner) = rounded(inherited.bottom_right) {
        element = element.rounded_br(corner);
    }
    if let Some(corner) = rounded(inherited.bottom_left) {
        element = element.rounded_bl(corner);
    }
    element
}

#[cfg(test)]
#[path = "corners_tests.rs"]
mod tests;
