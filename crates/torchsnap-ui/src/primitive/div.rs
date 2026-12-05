// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `div`: a flex or grid container with its sizing, its look in the
//! state of the actionable above, and its overflow per axis.

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::Size;
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::tokens::OverflowMode;

use super::{Context, TreeOwner, children, look, style};
use crate::theme::Theme;

pub(super) fn render<A: Clone + 'static>(
    props: &DivProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let element = style::apply_layout(div(), &props.layout);
    let element = style::apply_sizing(element, &props.sizing);
    let mut element = look::apply_look(element, &props.look, context, &theme);
    if let Some(key) = &props.key {
        let key = key.clone();
        element = element.debug_selector(move || key);
    }
    let overflow = props.overflow;
    let clip_x = overflow.x == OverflowMode::Hidden;
    let clip_y = overflow.y == OverflowMode::Hidden;
    let element = match (clip_x, clip_y) {
        (true, true) => element.overflow_hidden(),
        (true, false) => element.overflow_x_hidden(),
        (false, true) => element.overflow_y_hidden(),
        (false, false) => element,
    };
    let pressed = context.group.is_some() && props.look.pressed.is_some();
    if !overflow.scrolls() && !pressed {
        let children = children(&props.children, context, owner, window, cx);
        return element.children(children).into_any_element();
    }
    if !overflow.scrolls() {
        let element = look::apply_pressed(element.id(context.id()), &props.look, context, &theme);
        let children = children(&props.children, context, owner, window, cx);
        return element.children(children).into_any_element();
    }
    // A scroll container may shrink below its content, which is what makes
    // it scroll inside a parent of limited size, unless the author sets a
    // minimum of their own.
    // TODO: the scroll component with a bar per scrolling axis, always
    // shown for `scroll` and shown on overflow for `auto`, and the offset
    // kept by the node's key path (step 1.5 of the plan). Until then both
    // scroll without a bar.
    let mut element = element;
    if props.sizing.min.width == Size::Auto {
        element = element.min_w_0();
    }
    if props.sizing.min.height == Size::Auto {
        element = element.min_h_0();
    }
    let element = look::apply_pressed(element.id(context.id()), &props.look, context, &theme);
    let element = match (overflow.x.scrolls(), overflow.y.scrolls()) {
        (true, true) => element.overflow_scroll(),
        (true, false) => element.overflow_x_scroll(),
        (false, _) => element.overflow_y_scroll(),
    };
    let children = children(&props.children, context, owner, window, cx);
    element.children(children).into_any_element()
}
