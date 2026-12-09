// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The scroll component: a box that scrolls its content on the axes its
//! overflow says, with a scrollbar per scrolling axis. Host code builds it
//! directly, and the renderer of the layout primitives draws every `div`
//! that scrolls through it.

use super::child_id;
use super::scrollbar::{Scrollbar, ScrollbarVisibility, TRACK_WIDTH, reserves_strip};
use super::source::{Horizontal, ScrollSource};
use crate::a11y::{Accessible, Role};
use gpui::{
    AbsoluteLength, AnyElement, App, DefiniteLength, Div, ElementId, FocusHandle,
    InteractiveElement, IntoElement, KeyContext, Length, ParentElement, Pixels, Refineable,
    RenderOnce, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use torchsnap_ui_kit::tokens::OverflowMode;

/// A box that scrolls, sized like any other box. The caller sizes it with
/// the usual style methods (width, height, flex, minimum and maximum), and
/// it follows the rules of a CSS scroll container:
///
/// - Its content area takes the whole box on each axis, and the box's
///   maximum sizes. A box of `auto` height with a maximum is as tall as
///   its content up to that maximum and scrolls beyond it.
/// - Its minimum size is 0 unless the caller sets one, so as a flex item it
///   shrinks to the room its parent leaves and scrolls the rest.
///
/// It scrolls vertically with a bar shown when the content is larger,
/// unless [`ScrollView::overflow`] says otherwise. The scroll position lives
/// in keyed state under the id, or in a handle the caller passes with
/// [`ScrollView::track`] to scroll it from outside.
#[derive(IntoElement)]
pub struct ScrollView {
    id: ElementId,
    handle: Option<ScrollHandle>,
    focus: Option<FocusHandle>,
    focus_context: Option<KeyContext>,
    label: Option<SharedString>,
    x: OverflowMode,
    y: OverflowMode,
    scrollbars: ScrollbarVisibility,
    /// What the vertical track gives up at its top and at its bottom.
    track_inset: (f32, f32),
    /// Lays out the content area, whose children are the view's.
    content_style: Option<ContentStyle>,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

/// Styles the content area of a scroll view.
type ContentStyle = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

/// The area is a scroll view named by its owner.
fn accessible(label: &SharedString) -> Accessible {
    Accessible::labelled(Role::ScrollView, label.clone())
}

impl ScrollView {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            handle: None,
            focus: None,
            focus_context: None,
            label: None,
            x: OverflowMode::Visible,
            y: OverflowMode::Auto,
            scrollbars: ScrollbarVisibility::default(),
            track_inset: (0.0, 0.0),
            content_style: None,
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// Makes the area a named scroll view for assistive technology, such
    /// as "Settings page". Without a label the area is not exposed, which
    /// suits a scroll area inside a control that is a node of its own.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Scrolls with `handle` instead of the keyed one.
    #[must_use]
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    /// Makes the content area the element of `handle`'s focus, so the
    /// keyboard can reach the area.
    #[must_use]
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Puts `context` on the key path while the area has the focus ([`ScrollView::track_focus`]).
    #[must_use]
    pub fn focus_context(mut self, context: impl Into<KeyContext>) -> Self {
        self.focus_context = Some(context.into());
        self
    }

    /// What the view does with content larger than itself on each axis,
    /// with CSS's values: `scroll` and `auto` scroll and draw a bar,
    /// `scroll` always and `auto` when the content is larger; `hidden`
    /// cuts the content at the edge, `visible` lets it show past it.
    #[must_use]
    pub fn overflow(mut self, x: OverflowMode, y: OverflowMode) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    /// When the bars show. An axis with overflow `scroll` shows its bar
    /// always, as CSS does, unless this is [`ScrollbarVisibility::Never`].
    #[must_use]
    pub fn scrollbars(mut self, visibility: ScrollbarVisibility) -> Self {
        self.scrollbars = visibility;
        self
    }

    /// Keeps the vertical bar's track `top` points below the view's top
    /// and `bottom` points above its bottom, in points. The content still
    /// fills the whole view and scrolls under those ends. A page that runs
    /// under a transparent title bar insets the track by the bar's
    /// height, and by the window's corner radius at the bottom, so the
    /// thumb never reaches the bar or the rounded corners.
    #[must_use]
    pub fn inset_track(mut self, top: f32, bottom: f32) -> Self {
        self.track_inset = (top, bottom);
        self
    }

    /// Styles the content area the children stand in, such as making it a
    /// flex column. The area is as large as the view, so a percentage size
    /// of a child resolves against the view, and the children's own
    /// sizes make what scrolls.
    #[must_use]
    pub fn content_style(
        mut self,
        style: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.content_style = Some(Box::new(style));
        self
    }
}

impl Styled for ScrollView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for ScrollView {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// When the bar of an axis with overflow `mode` shows, given what the view
/// asked for.
fn visibility_on(requested: ScrollbarVisibility, mode: OverflowMode) -> ScrollbarVisibility {
    match (mode, requested) {
        (OverflowMode::Scroll, ScrollbarVisibility::Never) => ScrollbarVisibility::Never,
        (OverflowMode::Scroll, _) => ScrollbarVisibility::Always,
        (_, requested) => requested,
    }
}

/// `maximum` less the strip of a horizontal bar, which the content area
/// gives up. A maximum that is not a plain length stays as it is.
fn less_strip(maximum: Length, strip: bool) -> Length {
    match maximum {
        Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(length))) if strip => {
            Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(
                (length - px(TRACK_WIDTH)).max(Pixels::ZERO),
            )))
        }
        other => other,
    }
}

/// Whether a minimum size the caller set, or left out, is `auto`.
fn is_auto(minimum: Option<Length>) -> bool {
    matches!(minimum, None | Some(Length::Auto))
}

// A scroll view is two boxes. GPUI moves every child of a scrolling element
// by the scroll offset, absolutely placed ones too, so the bars cannot
// stand in it: the outer box takes the caller's style and holds the bars,
// and the content area inside it scrolls. The outer box is a column and
// the content area its flex item: it starts at its content's height and
// grows into or shrinks to the outer box, also where the outer box gets
// its height from flexing in a parent without a height of its own, which
// a percentage would not resolve against. The outer box's maximum, copied
// onto the content area, keeps the content from growing past it.

impl RenderOnce for ScrollView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = match self.handle {
            Some(handle) => handle,
            None => window
                .use_keyed_state(child_id(&self.id, "handle"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone(),
        };

        // A bar that is always shown takes a strip along the edge of the
        // outer box, so the content ends before it. The decision reads the
        // last layout, which is empty on the first frame; the bar asks for
        // the next frame once it saw the layout.
        let visibility_x = visibility_on(self.scrollbars, self.x);
        let visibility_y = visibility_on(self.scrollbars, self.y);
        let strip_x = self.x.scrolls()
            && reserves_strip(cx, visibility_x, Horizontal(handle.clone()).metrics());
        let strip_y = self.y.scrolls() && reserves_strip(cx, visibility_y, handle.metrics());

        let content = div().id(child_id(&self.id, "content"));
        let content = match self.content_style {
            Some(style) => style(content),
            None => content,
        };
        let mut content = content.w_full().flex_auto().min_h_0();
        if let Some(width) = self.style.max_size.width {
            content = content.max_w(width);
        }
        if let Some(height) = self.style.max_size.height {
            content = content.max_h(less_strip(height, strip_x));
        }
        let content = match (self.x.scrolls(), self.y.scrolls()) {
            (true, true) => content.overflow_scroll(),
            (true, false) => content.overflow_x_scroll(),
            (false, true) => content.overflow_y_scroll(),
            (false, false) => content,
        };
        // An axis that does not scroll keeps its own rule.
        let content = match (self.x, self.y) {
            (OverflowMode::Hidden, _) => content.overflow_x_hidden(),
            (_, OverflowMode::Hidden) => content.overflow_y_hidden(),
            _ => content,
        };
        let content = content
            .track_scroll(&handle)
            .when_some(self.focus.as_ref(), |content, focus| {
                content.track_focus(focus)
            })
            .when_some(self.focus_context, |content, context| {
                content.key_context(context)
            })
            .children(self.children);

        let mut outer = div().id(self.id.clone()).relative().flex().flex_col();
        if is_auto(self.style.min_size.width) {
            outer = outer.min_w_0();
        }
        if is_auto(self.style.min_size.height) {
            outer = outer.min_h_0();
        }
        let mut outer = match &self.label {
            Some(label) => accessible(label).apply(outer),
            None => outer,
        };
        // The caller's minimum, where it set one, wins over the 0 above.
        let mut style = self.style;
        if is_auto(style.min_size.width) {
            style.min_size.width = None;
        }
        if is_auto(style.min_size.height) {
            style.min_size.height = None;
        }
        outer.style().refine(&style);
        // The bars stand in the padding, which the content area, as the
        // outer box's percentage, does not count.
        if strip_y {
            outer = outer.pr(px(TRACK_WIDTH));
        }
        if strip_x {
            outer = outer.pb(px(TRACK_WIDTH));
        }

        let mut vertical = Scrollbar::new(child_id(&self.id, "scrollbar"), handle.clone())
            .visibility(visibility_y)
            .inset(self.track_inset.0, self.track_inset.1);
        let mut horizontal = Scrollbar::new(child_id(&self.id, "scrollbar-x"), Horizontal(handle))
            .horizontal()
            .visibility(visibility_x);
        if strip_x {
            vertical = vertical.short_of_corner();
        }
        if strip_y {
            horizontal = horizontal.short_of_corner();
        }
        outer
            .child(content)
            .when(self.y.scrolls(), |outer| outer.child(vertical))
            .when(self.x.scrolls(), |outer| outer.child(horizontal))
    }
}

#[cfg(test)]
#[path = "scroll_view_tests.rs"]
mod tests;
