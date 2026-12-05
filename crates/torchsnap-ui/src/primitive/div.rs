// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `div`: a flex or grid container with its sizing, its look in the
//! state of the actionable above, and its overflow per axis.

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::Size;
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::tokens::OverflowMode;

use super::{Context, TreeOwner, children, look, style};
use crate::scroll::Scrollbar;
use crate::scroll::source::Horizontal;
use crate::theme::Theme;

pub(super) fn render<A: Clone + 'static>(
    props: &DivProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    if props.overflow.scrolls() {
        return scroll_container(props, context, owner, &theme, window, cx);
    }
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
    let children = children(&props.children, context, owner, window, cx);
    if context.group.is_some() && props.look.pressed.is_some() {
        let element = look::apply_pressed(element.id(context.id()), &props.look, context, &theme);
        return element.children(children).into_any_element();
    }
    element.children(children).into_any_element()
}

// =========================================================
// Scroll container
// =========================================================

// A `div` that scrolls on an axis is two boxes: an outer one that takes
// the div's sizing and holds a scrollbar per scrolling axis, and the
// content area inside it that fills it, carries the layout and the look,
// and scrolls. The bars cannot stand in the content area, which moves
// every child it holds by the scroll offset.
//
// The scroll and focus handles live in keyed state under the node's path,
// which holds its key: a new tree with the same key keeps the offset, and
// a new key starts at 0. A scrolling div always has a key (its `check`).

fn scroll_container<A: Clone + 'static>(
    props: &DivProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let scroll = window
        .use_keyed_state(context.part("scroll"), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    // The focus handle makes the container a stop the keyboard can reach;
    // the walk that orders the tab stops comes in step 1.6 of the plan.
    let focus = window
        .use_keyed_state(context.part("focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();

    let mut outer = style::apply_sizing(div(), &props.sizing).relative();
    // A scroll container may shrink below its content, which is what makes
    // it scroll inside a parent of limited size, unless the author sets a
    // minimum of their own.
    if props.sizing.min.width == Size::Auto {
        outer = outer.min_w_0();
    }
    if props.sizing.min.height == Size::Auto {
        outer = outer.min_h_0();
    }
    if let Some(key) = &props.key {
        let key = key.clone();
        outer = outer.debug_selector(move || key);
    }

    let content = style::apply_layout(div(), &props.layout).size_full();
    let content = look::apply_look(content, &props.look, context, theme);
    let content = look::apply_pressed(content.id(context.id()), &props.look, context, theme);
    let (x, y) = (props.overflow.x, props.overflow.y);
    let content = match (x.scrolls(), y.scrolls()) {
        (true, true) => content.overflow_scroll(),
        (true, false) => content.overflow_x_scroll(),
        (false, _) => content.overflow_y_scroll(),
    };
    // The other axis keeps its own rule: `hidden` clips it, `visible` lets
    // the content show past the edge.
    let content = match (x, y) {
        (OverflowMode::Hidden, _) => content.overflow_x_hidden(),
        (_, OverflowMode::Hidden) => content.overflow_y_hidden(),
        _ => content,
    };
    let children = children(&props.children, context, owner, window, cx);
    let content = content
        .track_scroll(&scroll)
        .track_focus(&focus)
        .children(children);

    outer
        .child(content)
        .when(y.scrolls(), |outer| {
            let bar = Scrollbar::new(context.part("bar-y"), scroll.clone());
            outer.child(if y == OverflowMode::Scroll {
                bar.always_visible()
            } else {
                bar
            })
        })
        .when(x.scrolls(), |outer| {
            let bar =
                Scrollbar::new(context.part("bar-x"), Horizontal(scroll.clone())).horizontal();
            outer.child(if x == OverflowMode::Scroll {
                bar.always_visible()
            } else {
                bar
            })
        })
        .into_any_element()
}
