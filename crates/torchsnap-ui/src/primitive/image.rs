// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `image`: the owner's pixels, filling the box. The box goes to the
//! frame report once it is laid out, so the owner can decode the picture
//! for the size it is drawn at. Until the pixels are there the box holds
//! the placeholder of a picture, which a picture icon uses too. A picture
//! that does not come marks a large enough placeholder with the `photo`
//! glyph.

use std::rc::Rc;

use gpui::{
    AnimationExt, AnyElement, App, InteractiveElement, IntoElement, ParentElement, Styled,
    StyledImage, Window, canvas, div, img, point, px, size, svg,
};
use torchsnap_ui_kit::primitives::ImageProps;
use torchsnap_ui_kit::tokens::{Color, ImageFit, Radius, Style};

use super::report::ImageFrame;
use super::{Context, Picture, TreeOwner, animate, corners, style};
use crate::assets::{HeroIconAssets, hero_icon_path};
use crate::theme::Theme;

pub(super) fn render<A: Clone + 'static>(
    props: &ImageProps,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let fit = match props.fit {
        ImageFit::Contain => gpui::ObjectFit::Contain,
        ImageFit::Cover => gpui::ObjectFit::Cover,
    };
    let picture = match owner.image(&context.path, &props.source) {
        // GPUI gives a decoded `img` the picture's aspect, which sizes it
        // wherever its box's height is not known yet, such as while a
        // column measures its items: an 8 by 8 picture in an 80 by 60
        // box would lay out 80 by 80. Placed absolutely over the frame,
        // the picture takes the frame's box once it is laid out and adds
        // nothing to it, as the placeholder does.
        Picture::Ready(image) => {
            let picture = img(image)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(fit);
            let metrics = Theme::of(cx).metrics;
            corners::round(picture, None, &context.corners, &metrics).into_any_element()
        }
        waiting => placeholder(&waiting, context, window, cx),
    };
    let mut frame = div().relative().size_full();
    if let Some(report) = context.report.clone() {
        let (path, source, fit) = (context.path.clone(), props.source.clone(), props.fit);
        frame = frame.on_children_prepainted(move |bounds, _, _| {
            if let Some(bounds) = bounds.first() {
                report.image_drawn(ImageFrame {
                    path: path.clone(),
                    source: source.clone(),
                    fit,
                    bounds: *bounds,
                });
            }
        });
    }
    frame.child(picture).into_any_element()
}

/// The Heroicon a picture that does not come shows in its placeholder.
pub(super) const FAILED_GLYPH: &str = "photo";

/// The debug selector of that glyph, which tests find its bounds by.
pub(super) const FAILED_GLYPH_SELECTOR: &str = "failed-picture-glyph";

/// The least width and height, in points, of a box that shows the glyph.
/// Picture icons are 36 points at most, so their placeholders stay plain.
const MIN_GLYPH_BOX_SIDE: f32 = 48.0;

/// The glyph's side as a share of the box's height, and the side it stops
/// growing at.
const GLYPH_SHARE: f32 = 0.4;
const MAX_GLYPH_SIDE: f32 = 48.0;

/// What fills the box of a picture that is not `Ready`: the look of the
/// kit's `placeholder_block`, the placeholder fill rounded, as one element
/// the size of the box. On its way it pulses once the loading wait every
/// placeholder keeps has passed; a picture that does not come shows it at
/// once and still, with the `photo` glyph in its middle when the box is
/// large enough.
pub(super) fn placeholder(
    picture: &Picture,
    context: &Context,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let tint = Style {
        fill: Some(Color::Placeholder),
        radius: Some(Radius::Md),
        ..Style::default()
    };
    let block = style::apply_style(div().size_full(), &tint, &theme);
    let block = corners::round(block, tint.radius, &context.corners, &theme.metrics);
    if !matches!(picture, Picture::Loading) {
        let muted = style::colour(Color::TextMuted, &theme);
        return block.child(failed_glyph(muted)).into_any_element();
    }
    let wait = window.use_keyed_state(context.part("picture-wait"), cx, |_, _| {
        crate::loading::Debounce::default()
    });
    // The box keeps its room while it waits, so nothing moves when the
    // placeholder appears.
    if !crate::loading::Debounce::passed(&wait, cx) {
        return block.opacity(0.0).into_any_element();
    }
    if theme.reduce_motion {
        return block.into_any_element();
    }
    block
        .with_animation(
            context.part("picture-pulse"),
            animate::pulse(),
            |block, opacity| block.opacity(opacity),
        )
        .into_any_element()
}

/// The glyph of a failed picture over the whole placeholder. Whether it
/// shows and how large it is follow from the box, which is only known
/// once the box is laid out, so a canvas decides in its prepaint and lays
/// the glyph out there as an element of its own.
fn failed_glyph(colour: gpui::Hsla) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if width < MIN_GLYPH_BOX_SIDE || height < MIN_GLYPH_BOX_SIDE {
                return None;
            }
            // Layout rounds the glyph's box to whole points, so the side
            // is rounded first and the centring below uses the side drawn.
            let side = px((height * GLYPH_SHARE).min(MAX_GLYPH_SIDE).round());
            let mut glyph = svg()
                .path(hero_icon_path(&HeroIconAssets, FAILED_GLYPH))
                .size(side)
                .text_color(colour)
                .debug_selector(|| FAILED_GLYPH_SELECTOR.into())
                .into_any_element();
            let origin = bounds.center() - point(side / 2.0, side / 2.0);
            glyph.prepaint_as_root(origin, size(side, side).into(), window, cx);
            Some(glyph)
        },
        |_, glyph, window, cx| {
            if let Some(mut glyph) = glyph {
                glyph.paint(window, cx);
            }
        },
    )
    .size_full()
}
