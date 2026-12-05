// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Context, IntoElement, ParentElement, Render, ScrollHandle, Styled, TestAppContext,
    VisualTestContext, Window, div, px,
};

use super::*;
use crate::scroll::ScrollView;

/// A 320 by 160 pane that scrolls content of a given height.
struct Pane {
    scroll: ScrollHandle,
    content_height: f32,
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(320.)).h(px(160.)).child(
            ScrollView::new("pane")
                .track(&self.scroll)
                .size_full()
                .child(div().h(px(self.content_height))),
        )
    }
}

fn mount(cx: &mut TestAppContext, content_height: f32) -> (ScrollHandle, &mut VisualTestContext) {
    let scroll = ScrollHandle::new();
    let tracked = scroll.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Pane {
        scroll: tracked,
        content_height,
    });
    cx.run_until_parked();
    (scroll, cx)
}

#[gpui::test]
fn a_pane_with_taller_content_overflows_and_a_short_one_does_not(cx: &mut TestAppContext) {
    let (scroll, _) = mount(cx, 1000.);
    assert!(overflows(&scroll));
    let (scroll, _) = mount(cx, 40.);
    assert!(!overflows(&scroll));
}

#[gpui::test]
fn scrolling_from_outside_stays_within_the_content(cx: &mut TestAppContext) {
    let (scroll, _) = mount(cx, 1000.);
    let step = half_page(&scroll);
    assert_eq!(step, 80.0);
    scroll_by(&scroll, step);
    assert!((scrolled(&scroll) - step).abs() < 0.5);
    scroll_by(&scroll, -10_000.0);
    assert_eq!(scrolled(&scroll), 0.0);
    scroll_by(&scroll, 10_000.0);
    assert!((scrolled(&scroll) - f32::from(scroll.max_offset().y)).abs() < 0.5);
}

#[gpui::test]
fn a_pane_that_fits_its_content_does_not_move(cx: &mut TestAppContext) {
    let (scroll, _) = mount(cx, 40.);
    scroll_by(&scroll, LINE_STEP);
    assert_eq!(scrolled(&scroll), 0.0);
}
