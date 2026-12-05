// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `icon`: a Heroicon in its tone, an emoji, or a picture from the
//! owner. A spin of the `animate` above turns a Heroicon.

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
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let side = px(style::icon_side(props.size));
    let tone = look::tone_in(props.tone, &props.tone_in, context);
    let colour = style::tone_colour(tone, &theme.colors);
    let frame = div()
        .flex_none()
        .size(side)
        .flex()
        .items_center()
        .justify_center();
    let picture: AnyElement = match &props.icon {
        Icon::HeroIcon(name) => {
            let glyph = svg()
                .path(hero_icon_path(&HeroIconAssets, name))
                .size(side)
                .text_color(colour);
            match context.spin.clone() {
                None => glyph.into_any_element(),
                Some(id) => glyph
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
        // An emoji takes 80 % of its box, as a list row's does.
        Icon::Emoji(emoji) => div()
            .text_size(side * 0.8)
            .child(SharedString::from(emoji.clone()))
            .into_any_element(),
        other => match owner.icon_image(other) {
            Some(image) => img(image).size(side).into_any_element(),
            None => div().size(side).into_any_element(),
        },
    };
    frame.child(picture).into_any_element()
}
