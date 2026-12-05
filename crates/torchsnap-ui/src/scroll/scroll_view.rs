// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A scrolling `div` with a tracked handle and the scrollbar.

use super::child_id;
use super::scrollbar::Scrollbar;
use crate::a11y::{Accessible, Role};
use gpui::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Refineable,
    RenderOnce, ScrollHandle, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, div, px,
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
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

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
        let content = match self.max_height {
            // A height in percent of a parent that takes its content's
            // height resolves to nothing, so the content area carries the
            // cap itself.
            Some(max) => content.w_full().max_h(px(max)),
            None => content.size_full(),
        };
        let outer = div().id(self.id.clone()).relative();
        let outer = match self.max_height {
            Some(max) => outer.w_full().max_h(px(max)),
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
mod tests {
    use gpui::{
        Bounds, Context, Modifiers, MouseButton, Pixels, Point, Render, ScrollDelta, ScrollEvent,
        TestAppContext, VisualTestContext, point, px,
    };

    use super::*;

    #[test]
    fn a_labelled_area_is_a_scroll_view_node() {
        assert_eq!(
            accessible(&"Settings page".into()),
            Accessible::labelled(Role::ScrollView, "Settings page")
        );
    }

    const ROW: f32 = 20.0;
    const VIEWPORT: f32 = 100.0;
    const WIDTH: f32 = 200.0;

    /// A 200 by 100 window holding `rows` rows of 20 px, so 20 rows give
    /// 400 px of content and a 25 px thumb.
    struct Host {
        handle: ScrollHandle,
        rows: usize,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(WIDTH)).h(px(VIEWPORT)).child(
                ScrollView::new("scroller")
                    .track(&self.handle)
                    .children((0..self.rows).map(|row| {
                        div()
                            .h(px(ROW))
                            .child(format!("row {row}"))
                            .into_any_element()
                    })),
            )
        }
    }

    /// The same window with the scroll position left to the view.
    struct Untracked;

    impl Render for Untracked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(WIDTH))
                .h(px(VIEWPORT))
                .child(ScrollView::new("untracked").children((0..20).map(|row| {
                    div()
                        .h(px(ROW))
                        .child(format!("row {row}"))
                        .into_any_element()
                })))
        }
    }

    fn host(cx: &mut TestAppContext, rows: usize) -> (ScrollHandle, &mut VisualTestContext) {
        let handle = ScrollHandle::new();
        let shared = handle.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Host {
            handle: shared,
            rows,
        });
        settle(cx);
        (handle, cx)
    }

    /// Delivers the frame the scrollbar asked for after it saw the layout.
    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    fn thumb(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds("scrollbar-thumb")
    }

    fn wheel(cx: &mut VisualTestContext, dy: f32) {
        cx.simulate_event(ScrollEvent {
            position: point(px(50.), px(50.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            ..Default::default()
        });
        cx.run_until_parked();
    }

    /// A point `y` down the scrollbar's track, at the right window edge.
    fn on_track(y: f32) -> Point<Pixels> {
        point(px(WIDTH - 4.), px(y))
    }

    #[gpui::test]
    fn content_taller_than_the_viewport_scrolls(cx: &mut TestAppContext) {
        let (handle, cx) = host(cx, 20);
        assert_eq!(f32::from(handle.max_offset().y), 300.0);
        wheel(cx, -40.0);
        assert_eq!(f32::from(handle.offset().y), -40.0);
    }

    #[gpui::test]
    fn an_overflowing_view_shows_a_thumb_sized_to_the_viewport_share(cx: &mut TestAppContext) {
        let (_, cx) = host(cx, 20);
        let thumb = thumb(cx).expect("400 px in a 100 px viewport needs a thumb");
        assert_eq!(f32::from(thumb.size.height), 25.0);
        assert_eq!(f32::from(thumb.origin.y), 0.0);
    }

    #[gpui::test]
    fn content_that_fits_shows_no_thumb(cx: &mut TestAppContext) {
        let (_, cx) = host(cx, 3);
        assert!(thumb(cx).is_none());
    }

    #[gpui::test]
    fn the_thumb_follows_the_scroll_position(cx: &mut TestAppContext) {
        let (_, cx) = host(cx, 20);
        wheel(cx, -40.0);
        // Travel 75 px for a 300 px scroll range: 40 px scrolled is 10 px.
        let top = f32::from(thumb(cx).expect("overflowing").origin.y);
        assert!((top - 10.0).abs() < 0.01, "thumb top {top}");
    }

    #[gpui::test]
    fn a_click_on_the_track_jumps_there(cx: &mut TestAppContext) {
        let (handle, cx) = host(cx, 20);
        cx.simulate_click(on_track(50.), Modifiers::none());
        // The thumb centres on y 50, so its top sits at 37.5 of 75 travel.
        assert_eq!(f32::from(handle.offset().y), -150.0);
    }

    #[gpui::test]
    fn dragging_the_thumb_scrolls_until_the_button_comes_up(cx: &mut TestAppContext) {
        let (handle, cx) = host(cx, 20);
        cx.simulate_mouse_down(on_track(10.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(on_track(60.), MouseButton::Left, Modifiers::none());
        // Grabbed 10 px below the thumb's top, moved 50 px: top at 50 px.
        assert_eq!(f32::from(handle.offset().y), -200.0);
        cx.simulate_mouse_up(on_track(60.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(on_track(20.), MouseButton::Left, Modifiers::none());
        assert_eq!(f32::from(handle.offset().y), -200.0);
    }

    #[gpui::test]
    fn a_drag_past_the_ends_stops_at_the_ends(cx: &mut TestAppContext) {
        let (handle, cx) = host(cx, 20);
        cx.simulate_mouse_down(on_track(10.), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(on_track(900.), MouseButton::Left, Modifiers::none());
        assert_eq!(f32::from(handle.offset().y), -300.0);
        cx.simulate_mouse_move(on_track(-900.), MouseButton::Left, Modifiers::none());
        assert_eq!(f32::from(handle.offset().y), 0.0);
    }

    #[gpui::test]
    fn a_view_without_a_handle_keeps_its_own_position(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Untracked);
        settle(cx);
        wheel(cx, -40.0);
        let top = f32::from(thumb(cx).expect("overflowing").origin.y);
        assert!((top - 10.0).abs() < 0.01, "thumb top {top}");
        wheel(cx, -40.0);
        let top = f32::from(thumb(cx).expect("overflowing").origin.y);
        assert!((top - 20.0).abs() < 0.01, "thumb top {top}");
    }

    #[gpui::test]
    fn a_fitted_view_takes_the_height_of_content_below_its_cap(cx: &mut TestAppContext) {
        let height = crate::test_support::laid_out_height(cx, || {
            ScrollView::new("fitted")
                .fit_content(VIEWPORT)
                .child(div().h(px(40.)))
                .into_any_element()
        });
        assert_eq!(height, 40.0);
    }

    #[gpui::test]
    fn a_fitted_view_stops_at_its_cap_and_scrolls_the_rest(cx: &mut TestAppContext) {
        let handle = ScrollHandle::new();
        let tracked = handle.clone();
        let (bounds, cx) = crate::test_support::probe(cx, move || {
            ScrollView::new("fitted")
                .track(&tracked)
                .fit_content(VIEWPORT)
                .child(div().h(px(1000.)))
                .into_any_element()
        });
        settle(cx);
        assert_eq!(f32::from(bounds.size.height), VIEWPORT);
        assert_eq!(f32::from(handle.max_offset().y), 1000.0 - VIEWPORT);
    }
}
