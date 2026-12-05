// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `div`: a flex or grid container with its sizing, its look in the
//! state of the actionable above, and its overflow per axis.

use std::rc::Rc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, KeyContext, ParentElement, ScrollHandle,
    Styled, Window, div,
};
use torchsnap_ui_kit::Primitive;
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::tokens::OverflowMode;

use super::{CONTENT_FOCUS, Context, SCROLLER_FOCUS, TreeOwner, children, corners, look, style};
use crate::scroll::ScrollView;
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
    let element = sized(element, props, context);
    let mut element = look::apply_look(element, &props.look, context, &theme);
    let current = look::look_in(&props.look, context.state);
    element = corners::round(element, current.radius, &context.corners, &theme.metrics);
    if let Some(key) = &props.key {
        let key = key.clone();
        element = element.debug_selector(move || key);
    }
    if let Some(focus) = &context.stop_focus {
        element = element.track_focus(focus);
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
    let handed = corners::Handed::of_div(&props.layout, &current, &context.corners, &theme.metrics);
    let mut children = children(
        &props.children,
        &context.in_div(&props.layout),
        &handed,
        owner,
        window,
        cx,
    );
    children
        .extend(look::focus_ring(&props.look, context, &theme).map(IntoElement::into_any_element));
    if props.look.pressed.is_some() && look::pointer_group(context).is_some() {
        let element = look::apply_pressed(element.id(context.id()), &props.look, context, &theme);
        return element.children(children).into_any_element();
    }
    element.children(children).into_any_element()
}

/// Sizes the `div`'s element in its parent, or, when an actionable or an
/// animate around it took its sizing over, fills that one's element.
fn sized<E: Styled, A>(element: E, props: &DivProps<Primitive<A>>, context: &Context) -> E {
    if context.fills_wrapper {
        style::fill_wrapper(element)
    } else {
        style::apply_sizing(element, &props.sizing, context.grid)
    }
}

// =========================================================
// Scroll container
// =========================================================

// A `div` that scrolls on an axis is drawn as a `ScrollView`: the view
// takes the div's sizing like any box, and its content area carries the
// layout and the look. The div keeps its scroll handle and its focus
// handle in keyed state under the node's key path: a new tree with the
// same keys above it keeps them, wherever unkeyed nodes moved, and a new
// key starts over. A scrolling div always has a key (its `check`). The
// scroll handle goes to the frame report, so the owner can scroll the div
// from the keyboard.

fn scroll_container<A: Clone + 'static>(
    props: &DivProps<Primitive<A>>,
    context: &Context,
    owner: &Rc<dyn TreeOwner<A>>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // The focus handle makes the content area a stop the keyboard can
    // reach; the owner moves the focus along the stops of `stops`.
    let focus = context.stop_handle(context.state("focus"), window, cx);
    let handle = window
        .use_keyed_state(context.state("scroll"), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    if let Some(report) = &context.report {
        report.scroller_drawn(context.path.clone(), handle.clone());
    }
    let mut view = ScrollView::new(context.part("scroll-view"))
        .overflow(props.overflow.x, props.overflow.y)
        .scrollbars(context.scrollbars)
        .track(&handle);
    if let Some(focus) = &focus {
        let mut context = KeyContext::default();
        context.add(CONTENT_FOCUS);
        context.add(SCROLLER_FOCUS);
        view = view.track_focus(focus).focus_context(context);
    }
    let view = sized(view, props, context);

    let layout = props.layout;
    let look = props.look;
    let key = props.key.clone();
    let (context_in, theme) = (context.clone(), *theme);
    let view = view.content_style(move |content| {
        let content = style::apply_layout(content, &layout);
        let content = look::apply_look(content, &look, &context_in, &theme);
        let content = look::apply_pressed(content, &look, &context_in, &theme);
        match key {
            Some(key) => content.debug_selector(move || key),
            None => content,
        }
    });
    // A tabgroup's member below scrolls itself into this area.
    let inner = Context {
        scroller: Some(handle),
        ..context.in_div(&props.layout)
    };
    // The content ignores the corners it stands in, so nothing is handed
    // on.
    let handed = corners::Handed::default();
    view.children(children(
        &props.children,
        &inner,
        &handed,
        owner,
        window,
        cx,
    ))
    .into_any_element()
}
