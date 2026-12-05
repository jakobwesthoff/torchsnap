// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A scrolling `div` with a tracked handle and the scrollbar.

use super::child_id;
use super::scrollbar::Scrollbar;
use crate::a11y::{Accessible, Role};
use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, px,
};

/// A vertically scrolling area with an overlay scrollbar. It fills its
/// parent unless a size is set. The scroll position lives in keyed state
/// under the id, or in a handle the caller passes with
/// [`ScrollView::track`] to scroll it from outside.
#[derive(IntoElement)]
pub struct ScrollView {
    id: ElementId,
    handle: Option<ScrollHandle>,
    label: Option<SharedString>,
    /// Set: the view is as tall as its content up to this many points and
    /// scrolls beyond, instead of filling its parent.
    max_height: Option<f32>,
    /// Set: the view is as tall as its content, and gives way to the
    /// height its parent has, scrolling the rest.
    natural: bool,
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
            label: None,
            max_height: None,
            natural: false,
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

    /// Makes the view as tall as its content, at most `max_height` points,
    /// for a place whose parent has no height of its own to fill, such as
    /// a column of text that grows with its content. Taller content
    /// scrolls.
    #[must_use]
    pub fn fit_content(mut self, max_height: f32) -> Self {
        self.max_height = Some(max_height);
        self
    }

    /// Styles the content area the children stand in, such as making it a
    /// flex column. The area is as large as the view, so a percentage size
    /// of a child resolves against the view, and the children's own
    /// heights make what scrolls.
    #[must_use]
    pub fn content_style(
        mut self,
        style: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.content_style = Some(Box::new(style));
        self
    }

    /// Makes the view as tall as its content and, as a flex item, shrinks
    /// it to the height its parent leaves, so the rest scrolls. The content
    /// area takes a percentage of the view, which has that height once the
    /// parent has laid it out.
    #[must_use]
    pub fn natural_height(mut self) -> Self {
        self.natural = true;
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

impl RenderOnce for ScrollView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = match self.handle {
            Some(handle) => handle,
            None => window
                .use_keyed_state(child_id(&self.id, "handle"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone(),
        };
        let content = div().id(child_id(&self.id, "content"));
        let content = match self.content_style {
            Some(style) => style(content),
            None => content,
        };
        let content = match self.max_height {
            // A height in percent of a parent that takes its content's
            // height resolves to nothing, so the content area carries the
            // cap itself.
            Some(max) => content.w_full().max_h(px(max)),
            None if self.natural => content.w_full().max_h_full(),
            None => content.size_full(),
        };
        let outer = div().id(self.id.clone()).relative();
        let outer = match self.max_height {
            Some(max) => outer.w_full().max_h(px(max)),
            None if self.natural => outer.w_full().flex_shrink(1.0).min_h_0(),
            None => outer.size_full(),
        };
        let mut outer = match &self.label {
            Some(label) => accessible(label).apply(outer),
            None => outer,
        };
        outer.style().refine(&self.style);
        outer
            .child(
                content
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .children(self.children),
            )
            .child(Scrollbar::new(child_id(&self.id, "scrollbar"), handle))
    }
}

#[cfg(test)]
#[path = "scroll_view_tests.rs"]
mod tests;
