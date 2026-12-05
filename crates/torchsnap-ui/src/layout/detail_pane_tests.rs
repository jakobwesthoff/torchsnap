// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Render, ScrollHandle, TestAppContext,
    VisualTestContext,
};

use super::*;

struct Pane {
    focus: FocusHandle,
    scroll: ScrollHandle,
    content_height: f32,
    footer: Option<f32>,
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pane = DetailPane::new("detail", "Detail", &self.focus, &self.scroll)
            .child(div().h(px(self.content_height)));
        let pane = match self.footer {
            Some(height) => pane.footer(div().debug_selector(|| "footer".into()).h(px(height))),
            None => pane,
        };
        div()
            .debug_selector(|| "pane".into())
            .w(px(320.))
            .h(px(160.))
            .child(pane)
    }
}

fn mount(cx: &mut TestAppContext, content_height: f32) -> (Entity<Pane>, &mut VisualTestContext) {
    let (pane, cx) = cx.add_window_view(move |_, cx| Pane {
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
        content_height,
        footer: None,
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

fn mount_with_footer(
    cx: &mut TestAppContext,
    content_height: f32,
    footer: f32,
) -> (Entity<Pane>, &mut VisualTestContext) {
    let (pane, cx) = cx.add_window_view(move |_, cx| Pane {
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
        content_height,
        footer: Some(footer),
    });
    cx.run_until_parked();
    (pane, cx)
}

#[gpui::test]
fn a_footer_stays_at_the_bottom_at_its_own_height_and_the_content_gets_the_rest(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = mount_with_footer(cx, 40., 60.);
    let outer = cx.debug_bounds("pane").expect("the pane");
    let footer = cx.debug_bounds("footer").expect("the footer");
    assert_eq!(f32::from(footer.size.height), 60.);
    assert_eq!(
        f32::from(footer.bottom()),
        f32::from(outer.bottom()) - DetailPane::BORDER
    );
    // 160 high, a border above and below, the footer: what is left is
    // the scrolled area's viewport.
    let viewport = f32::from(scroll_of(&pane, cx).bounds().size.height);
    assert_eq!(viewport, 160. - 2. * DetailPane::BORDER - 60.);
    assert!(!overflows(&scroll_of(&pane, cx)));
}

#[gpui::test]
fn content_taller_than_what_the_footer_leaves_scrolls_and_the_footer_stays(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = mount_with_footer(cx, 400., 60.);
    assert!(overflows(&scroll_of(&pane, cx)));
    let outer = cx.debug_bounds("pane").expect("the pane");
    let footer = cx.debug_bounds("footer").expect("the footer");
    assert_eq!(
        f32::from(footer.bottom()),
        f32::from(outer.bottom()) - DetailPane::BORDER
    );
}

#[gpui::test]
fn a_pane_without_a_footer_gives_its_content_the_whole_height(cx: &mut TestAppContext) {
    let (pane, cx) = mount(cx, 40.);
    assert!(cx.debug_bounds("footer").is_none());
    let viewport = f32::from(scroll_of(&pane, cx).bounds().size.height);
    assert_eq!(viewport, 160. - 2. * DetailPane::BORDER);
}

struct StyledPane {
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Render for StyledPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(320.)).h(px(160.)).child(
            DetailPane::new("detail", "Detail", &self.focus, &self.scroll)
                .content_style(|content| content.flex().flex_col().gap(px(10.)))
                .child(
                    div()
                        .debug_selector(|| "first".into())
                        .h(px(100.))
                        .flex_none(),
                )
                .child(
                    div()
                        .debug_selector(|| "second".into())
                        .h(px(100.))
                        .flex_none(),
                ),
        )
    }
}

#[gpui::test]
fn the_content_style_lays_out_the_children_and_what_they_take_beyond_the_pane_scrolls(
    cx: &mut TestAppContext,
) {
    let (pane, cx) = cx.add_window_view(|_, cx| StyledPane {
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
    });
    cx.run_until_parked();
    let first = cx.debug_bounds("first").expect("the first child");
    let second = cx.debug_bounds("second").expect("the second child");
    assert_eq!(f32::from(second.top() - first.bottom()), 10.0);
    let scroll = cx.read_entity(&pane, |pane, _| pane.scroll.clone());
    assert!(overflows(&scroll));
}
