// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{
    Bounds, InteractiveElement, IntoElement, Modifiers, Pixels, Styled, TestAppContext, div, px,
};

use super::*;
use crate::controls::testing::press;
use crate::test_support::{both_themes, laid_out_height, probe};

fn body() -> gpui::Stateful<gpui::Div> {
    div().id("body").h(px(20.)).debug_selector(|| "body".into())
}

#[test]
fn the_chevron_follows_the_state() {
    assert_eq!(chevron(true), CHEVRON_DOWN);
    assert_eq!(chevron(false), CHEVRON_RIGHT);
}

#[test]
fn the_header_is_a_button_named_by_its_label() {
    assert_eq!(
        accessible(&"Permissions".into()),
        Accessible::labelled(Role::Button, "Permissions")
    );
}

#[gpui::test]
fn closed_it_is_a_header_and_open_it_adds_its_content(cx: &mut TestAppContext) {
    let closed = laid_out_height(cx, || {
        Disclosure::new("d", "Permissions")
            .child(body())
            .into_any_element()
    });
    assert_eq!(
        closed,
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
    let open = laid_out_height(cx, || {
        Disclosure::new("d", "Permissions")
            .default_open(true)
            .child(body())
            .into_any_element()
    });
    assert_eq!(
        open,
        f32::from(crate::theme::Metrics::standard().control_lg) + 20.0
    );
}

fn header(cx: &mut gpui::VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("disclosure-header").expect("the header")
}

fn content_shows(cx: &mut gpui::VisualTestContext) -> bool {
    cx.debug_bounds("body").is_some()
}

#[gpui::test]
fn a_click_toggles_and_reports_the_new_state(cx: &mut TestAppContext) {
    let toggles = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let toggles = toggles.clone();
        move || {
            let toggles = toggles.clone();
            Disclosure::new("d", "Permissions")
                .on_toggle(move |open, _, _| toggles.borrow_mut().push(*open))
                .child(body())
                .into_any_element()
        }
    });
    assert!(!content_shows(cx));
    let at = header(cx).center();
    cx.simulate_click(at, Modifiers::none());
    assert!(content_shows(cx));
    cx.simulate_click(at, Modifiers::none());
    assert!(!content_shows(cx));
    assert_eq!(*toggles.borrow(), [true, false]);
}

#[gpui::test]
fn the_header_is_a_tab_stop_that_toggles_on_enter_and_space(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        Disclosure::new("d", "Permissions")
            .child(body())
            .into_any_element()
    });
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    assert!(content_shows(cx));
    press(cx, "space");
    assert!(!content_shows(cx));
    cx.simulate_keystrokes("a");
    assert!(!content_shows(cx));
}

#[gpui::test]
fn the_ring_stands_off_the_header_with_grown_corners(cx: &mut TestAppContext) {
    use crate::controls::testing::{focus_first_tab_stop, ring_quad};
    use crate::focus_ring::REACH;

    let (_, cx) = probe(cx, || {
        Disclosure::new("d", "Permissions").into_any_element()
    });
    let header = cx.debug_bounds("disclosure-header").expect("laid out");
    focus_first_tab_stop(cx);
    let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
    let reach = px(REACH);
    assert_eq!(ring.origin, header.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, header.size + gpui::size(reach * 2., reach * 2.));
    assert_eq!(radius, 6. + REACH);
}

#[test]
fn a_focused_header_shows_the_focus_ring() {
    let (before, after) = crate::controls::testing::ring_pixels(
        || Disclosure::new("d", "Permissions").into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn the_state_survives_a_re_render_and_ends_with_the_id(cx: &mut TestAppContext) {
    let generation = Rc::new(Cell::new(0_usize));
    let (_, cx) = probe(cx, {
        let generation = generation.clone();
        move || {
            Disclosure::new(("d", generation.get()), "Permissions")
                .child(body())
                .into_any_element()
        }
    });
    let at = header(cx).center();
    cx.simulate_click(at, Modifiers::none());
    assert!(content_shows(cx));

    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(content_shows(cx), "same id keeps the state");

    generation.set(1);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(!content_shows(cx), "a new id starts from the default");
}

#[test]
fn a_header_under_the_pointer_takes_half_the_selection_colour() {
    for theme in both_themes() {
        assert_eq!(
            hover_fill(&theme.colors),
            theme.colors.selection.opacity(0.5)
        );
    }
}
