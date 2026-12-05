// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An `image`: the owner's pixels, filling the box.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Styled, StyledImage, Window, div, img};
use torchsnap_ui_kit::primitives::ImageProps;
use torchsnap_ui_kit::tokens::ImageFit;

use super::{Context, TreeOwner};

pub(super) fn render<A: Clone + 'static>(
    props: &ImageProps,
    _: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    let fit = match props.fit {
        ImageFit::Contain => gpui::ObjectFit::Contain,
        ImageFit::Cover => gpui::ObjectFit::Cover,
    };
    match owner.image(&props.source) {
        Some(image) => img(image).size_full().object_fit(fit).into_any_element(),
        None => div().size_full().into_any_element(),
    }
}
