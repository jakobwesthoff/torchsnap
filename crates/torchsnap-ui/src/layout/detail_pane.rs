// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pane beside a list that shows the selected item in full. It is a
//! tab stop: focused, Up and Down scroll it by a line and Page Up and Page
//! Down by a page. Its owner scrolls it from outside too, half a page at a
//! time ([`scroll_by`], [`half_page`]), while focus stays elsewhere, and
//! asks [`overflows`] whether there is anything to scroll.

use gpui::{
    AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, ScrollHandle, SharedString, Stateful, Styled, Window, div, point, px,
};

use crate::a11y::{Accessible, Role};
use crate::scroll::ScrollView;
use crate::theme;

/// How far Up and Down move the pane: one line of body text.
pub const LINE_STEP: f32 = 20.0;

/// The distance `handle` is scrolled from the top, in points.
pub fn scrolled(handle: &ScrollHandle) -> f32 {
    -f32::from(handle.offset().y)
}

/// Whether the content is taller than the pane.
pub fn overflows(handle: &ScrollHandle) -> bool {
    f32::from(handle.max_offset().y) > 0.0
}

/// Half the pane's height, the step of a scroll from outside.
pub fn half_page(handle: &ScrollHandle) -> f32 {
    f32::from(handle.bounds().size.height) / 2.0
}

/// Scrolls `handle` by `distance` points, down when positive, kept within
/// the content.
pub fn scroll_by(handle: &ScrollHandle, distance: f32) {
    let limit = f32::from(handle.max_offset().y).max(0.0);
    let target = (scrolled(handle) + distance).clamp(0.0, limit);
    handle.set_offset(point(px(0.), px(-target)));
}

#[derive(IntoElement)]
pub struct DetailPane {
    id: ElementId,
    label: SharedString,
    focus: FocusHandle,
    scroll: ScrollHandle,
    footer: Option<AnyElement>,
    content_style: Option<ContentStyle>,
    children: Vec<AnyElement>,
}

impl DetailPane {
    /// The width of the border the pane draws, in the focus ring's colour
    /// while it has focus and transparent otherwise.
    pub const BORDER: f32 = 1.0;

    /// `focus` makes the pane a tab stop and `scroll` lets its owner scroll
    /// it; both outlive the frame. `label` names the pane for assistive
    /// technology.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        focus: &FocusHandle,
        scroll: &ScrollHandle,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            focus: focus.clone(),
            scroll: scroll.clone(),
            footer: None,
            content_style: None,
            children: Vec::new(),
        }
    }

    /// Content that stays at the pane's bottom at its natural height,
    /// outside the scrolled area, which takes the height that is left.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl DetailPane {
    /// Styles the scrolled area the children stand in, see
    /// [`ScrollView::content_style`].
    #[must_use]
    pub fn content_style(
        mut self,
        style: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.content_style = Some(Box::new(style));
        self
    }
}

/// Styles the scrolled area of a [`DetailPane`].
type ContentStyle = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

impl ParentElement for DetailPane {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for DetailPane {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let focused = self.focus.is_focused(window);
        let scroll = self.scroll.clone();
        let content = self.children;
        let pane = div()
            .id(self.id.clone())
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .border(px(Self::BORDER))
            .border_color(if focused {
                palette.accent
            } else {
                gpui::transparent_black()
            })
            .on_key_down(move |event, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let page = f32::from(scroll.bounds().size.height);
                let distance = match event.keystroke.key.as_str() {
                    "up" => -LINE_STEP,
                    "down" => LINE_STEP,
                    "pageup" => -page,
                    "pagedown" => page,
                    _ => return,
                };
                scroll_by(&scroll, distance);
                cx.stop_propagation();
                cx.refresh_windows();
            })
            .child({
                let view = ScrollView::new(("detail-scroll", 0usize))
                    .track(&self.scroll)
                    .w_full()
                    .h_auto()
                    .flex_1()
                    .min_h_0()
                    .children(content);
                match self.content_style {
                    Some(style) => view.content_style(style),
                    None => view,
                }
            })
            .children(self.footer);
        Accessible::labelled(Role::Group, self.label).apply(pane)
    }
}

#[cfg(test)]
#[path = "detail_pane_tests.rs"]
mod tests;
