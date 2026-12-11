// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `icon`: a Heroicon in its colour per state, an emoji, a template
//! icon from the owner in the icon's colour, or a picture from the owner,
//! which shows the placeholder of a picture until it is there. A spin of
//! the `animate` above turns a Heroicon.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div,
    img, px, svg,
};
use torchsnap_ui_kit::Icon;
use torchsnap_ui_kit::primitives::IconProps;

use super::{Context, TreeOwner, look, style};
use crate::assets::{HeroIconAssets, hero_icon_path};
use crate::theme::Theme;

/// One turn of a spinning icon.
const SPIN_PERIOD: Duration = Duration::from_millis(1000);

pub(super) fn render<A: Clone + 'static>(
    props: &IconProps,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let side = theme.metrics.icon(props.size);
    let color = look::color_in(props.color, &props.color_in, context);
    let colour = style::colour(color, &theme);
    let frame = div()
        .flex_none()
        .size(side)
        .flex()
        .items_center()
        .justify_center();
    let picture: AnyElement = match &props.icon {
        Icon::HeroIcon(name) => {
            // An SVG takes its colour from its own style, not from the
            // frame's, so the state colours go on the glyph.
            let glyph = svg()
                .path(hero_icon_path(&HeroIconAssets, name))
                .size(side)
                .text_color(colour);
            match context.spin.clone() {
                None => look::with_pointer_colours(glyph, &props.color_in, context, &theme),
                // TODO: a spinning glyph shows no pressed colour. GPUI keeps
                // the pressed state of an element with an id only, and an
                // SVG with an id (`Stateful<Svg>`) can no longer be rotated,
                // which only `Svg` itself offers.
                Some(id) => look::with_hover_colour(glyph, &props.color_in, context, &theme)
                    .with_animation(
                        id,
                        gpui::Animation::new(SPIN_PERIOD).repeat(),
                        |glyph, turn| {
                            glyph.with_transformation(gpui::Transformation::rotate(
                                gpui::percentage(turn),
                            ))
                        },
                    )
                    .into_any_element(),
            }
        }
        // The check lets one grapheme cluster through, which a font may
        // still draw as a run of glyphs. The box clips what runs past it,
        // around the icon's middle; one emoji's ink, which at `xl` reaches
        // past the icon's side, stays whole.
        Icon::Emoji(emoji) => div()
            .flex_none()
            .size(px(style::emoji_clip_side(props.size)))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(style::emoji_size(props.size)))
            .child(SharedString::from(emoji.clone()))
            .into_any_element(),
        other if let Some(svg_file) = owner.template_icon(other) => svg()
            .external_path(svg_file.to_string_lossy().into_owned())
            .size(side)
            .text_color(colour)
            .into_any_element(),
        other => match owner.icon_image(other, f32::from(side)) {
            super::Picture::Ready(image) => img(image).size(side).into_any_element(),
            waiting => div()
                .size(side)
                .child(super::image::placeholder(&waiting, context, window, cx))
                .into_any_element(),
        },
    };
    frame.child(picture).into_any_element()
}
