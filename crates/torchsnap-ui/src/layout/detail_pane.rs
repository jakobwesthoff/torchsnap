// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pane beside a list that shows the selected item in full. It is a
//! tab stop: focused, Up and Down scroll it by a line and Page Up and Page
//! Down by a page. Its owner scrolls it from outside too, half a page at a
//! time ([`scroll_by`], [`half_page`]), while focus stays elsewhere, and
//! asks [`overflows`] whether there is anything to scroll.

use gpui::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, ScrollHandle, SharedString, Styled, Window, div, point, px,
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
    loading: bool,
    children: Vec<AnyElement>,
}

impl DetailPane {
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
            loading: false,
            children: Vec::new(),
        }
    }

    /// Shows that the selected item's detail is on its way in place of the
    /// children.
    #[must_use]
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
}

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
        let content: Vec<AnyElement> = if self.loading {
            vec![
                div()
                    .p(px(16.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted)
                    .child("Loading")
                    .into_any_element(),
            ]
        } else {
            self.children
        };
        let pane = div()
            .id(self.id.clone())
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .border_1()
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
            .child(
                ScrollView::new(("detail-scroll", 0usize))
                    .track(&self.scroll)
                    .size_full()
                    .children(content),
            );
        Accessible::labelled(Role::Group, self.label).apply(pane)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext as _, Context, Entity, FocusHandle, Render, ScrollHandle, TestAppContext,
        VisualTestContext,
    };

    use super::*;

    struct Pane {
        focus: FocusHandle,
        scroll: ScrollHandle,
        content_height: f32,
        loading: bool,
    }

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(320.)).h(px(160.)).child(
                DetailPane::new("detail", "Detail", &self.focus, &self.scroll)
                    .loading(self.loading)
                    .child(div().h(px(self.content_height))),
            )
        }
    }

    fn mount(
        cx: &mut TestAppContext,
        content_height: f32,
    ) -> (Entity<Pane>, &mut VisualTestContext) {
        let (pane, cx) = cx.add_window_view(move |_, cx| Pane {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            content_height,
            loading: false,
        });
        cx.run_until_parked();
        (pane, cx)
    }

    fn scroll_of(pane: &Entity<Pane>, cx: &mut VisualTestContext) -> ScrollHandle {
        cx.read_entity(pane, |pane, _| pane.scroll.clone())
    }

    #[gpui::test]
    fn a_pane_taller_content_overflows_and_a_short_one_does_not(cx: &mut TestAppContext) {
        let (pane, cx) = mount(cx, 1000.);
        assert!(overflows(&scroll_of(&pane, cx)));
        let (pane, cx) = mount(cx, 40.);
        assert!(!overflows(&scroll_of(&pane, cx)));
    }

    #[gpui::test]
    fn scrolling_from_outside_stays_within_the_content(cx: &mut TestAppContext) {
        let (pane, cx) = mount(cx, 1000.);
        let scroll = scroll_of(&pane, cx);
        let step = half_page(&scroll);
        assert!(step > 0.0);
        scroll_by(&scroll, step);
        assert!((scrolled(&scroll) - step).abs() < 0.5);
        scroll_by(&scroll, -10_000.0);
        assert_eq!(scrolled(&scroll), 0.0);
        scroll_by(&scroll, 10_000.0);
        assert!((scrolled(&scroll) - f32::from(scroll.max_offset().y)).abs() < 0.5);
    }

    #[gpui::test]
    fn the_arrows_scroll_the_focused_pane(cx: &mut TestAppContext) {
        let (pane, cx) = mount(cx, 1000.);
        let focus = cx.read_entity(&pane, |pane, _| pane.focus.clone());
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        let scroll = scroll_of(&pane, cx);

        cx.simulate_keystrokes("down down");
        assert!((scrolled(&scroll) - 2.0 * LINE_STEP).abs() < 0.5);
        cx.simulate_keystrokes("up");
        assert!((scrolled(&scroll) - LINE_STEP).abs() < 0.5);
        cx.simulate_keystrokes("pagedown");
        assert!(scrolled(&scroll) > LINE_STEP + 100.0);
    }

    #[gpui::test]
    fn the_arrows_do_nothing_while_the_pane_is_not_focused(cx: &mut TestAppContext) {
        let (pane, cx) = mount(cx, 1000.);
        cx.simulate_keystrokes("down");
        assert_eq!(scrolled(&scroll_of(&pane, cx)), 0.0);
    }
}
