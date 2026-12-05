// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use gpui::{Bounds, IntoElement, Modifiers, Pixels, Point, TestAppContext};

use super::*;
use crate::controls::testing::press;
use crate::test_support::{both_themes, laid_out_height, probe};

fn centre(bounds: Bounds<Pixels>) -> Point<Pixels> {
    bounds.center()
}

#[test]
fn a_kind_of_banner_is_drawn_in_one_scale() {
    assert_eq!(scale(BannerKind::Error), Scale::Danger);
    assert_eq!(scale(BannerKind::Info), Scale::Accent);
    assert_eq!(scale(BannerKind::Notice), Scale::Neutral);
}

#[test]
fn an_error_and_an_info_banner_write_in_their_text_colour_on_tints_of_their_fill() {
    for theme in both_themes() {
        let palette = theme.colors;
        assert_eq!(
            colours(BannerKind::Error, &theme),
            (palette.danger_text, palette.danger)
        );
        assert_eq!(
            colours(BannerKind::Info, &theme),
            (palette.accent_text, palette.accent)
        );
        assert_eq!(
            colours(BannerKind::Notice, &theme),
            (palette.text_secondary, palette.text_secondary)
        );
    }
}

/// The strengths of a banner's washes: an error and an info banner have an
/// edge of 30 % and a fill of 10 % of their hue, a notice the plain border
/// and subtle surface, and a button under the pointer 12 %.
#[test]
fn a_banner_edge_fill_and_hover_are_washes_of_its_hue() {
    for theme in both_themes() {
        let palette = theme.colors;
        for kind in [BannerKind::Error, BannerKind::Info] {
            let (_, hue) = colours(kind, &theme);
            assert_eq!(edge(kind, hue, &palette), hue.opacity(0.3), "{kind:?}");
            assert_eq!(fill(kind, hue, &palette), hue.opacity(0.1), "{kind:?}");
        }
        let (_, hue) = colours(BannerKind::Notice, &theme);
        assert_eq!(edge(BannerKind::Notice, hue, &palette), palette.border);
        assert_eq!(
            fill(BannerKind::Notice, hue, &palette),
            palette.surface_subtle
        );
        assert_eq!(hover_fill(hue), hue.opacity(0.12));
    }
}

#[gpui::test]
fn a_one_line_banner_has_its_fixed_height(cx: &mut TestAppContext) {
    for kind in [BannerKind::Error, BannerKind::Info, BannerKind::Notice] {
        let plain = laid_out_height(cx, move || {
            Banner::new("b", kind, "Something happened").into_any_element()
        });
        assert_eq!(plain, Banner::HEIGHT, "{kind:?}");
        let full = laid_out_height(cx, move || {
            Banner::new("b", kind, "Something happened")
                .action("Restart", |_, _| {})
                .dismiss("Dismiss", |_, _| {})
                .into_any_element()
        });
        assert_eq!(full, Banner::HEIGHT, "{kind:?} with buttons");
    }
}

#[test]
fn an_error_is_an_alert_and_the_rest_are_status_and_each_carries_its_message() {
    let message: SharedString = "No network".into();
    assert_eq!(
        accessible(BannerKind::Error, &message),
        Accessible::labelled(Role::Alert, "No network")
    );
    assert_eq!(
        accessible(BannerKind::Info, &message),
        Accessible::labelled(Role::Status, "No network")
    );
    assert_eq!(
        accessible(BannerKind::Notice, &message),
        Accessible::labelled(Role::Status, "No network")
    );
}

/// A banner with a counting action and dismiss button.
fn counting(
    action: &Rc<Cell<u32>>,
    dismissed: &Rc<Cell<u32>>,
) -> impl Fn() -> gpui::AnyElement + 'static {
    let action = action.clone();
    let dismissed = dismissed.clone();
    move || {
        let action = action.clone();
        let dismissed = dismissed.clone();
        Banner::new("b", BannerKind::Info, "Restart to finish")
            .action("Restart", move |_, _| action.set(action.get() + 1))
            .dismiss("Dismiss", move |_, _| dismissed.set(dismissed.get() + 1))
            .into_any_element()
    }
}

#[gpui::test]
fn a_named_banner_names_its_buttons_after_itself(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        Banner::new("b", BannerKind::Error, "Could not save")
            .selector("save-failure")
            .action("Retry", |_, _| {})
            .dismiss("Dismiss", |_, _| {})
            .into_any_element()
    });
    assert!(cx.debug_bounds("save-failure-action").is_some());
    assert!(cx.debug_bounds("save-failure-dismiss").is_some());
    assert!(cx.debug_bounds("banner-action").is_none());
    assert!(cx.debug_bounds("banner-dismiss").is_none());
}

#[gpui::test]
fn the_buttons_fire_on_click(cx: &mut TestAppContext) {
    let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (_, cx) = probe(cx, counting(&action, &dismissed));

    let action_bounds = cx
        .debug_bounds("banner-action")
        .expect("the action is drawn");
    cx.simulate_click(centre(action_bounds), Modifiers::none());
    assert_eq!((action.get(), dismissed.get()), (1, 0));

    let dismiss_bounds = cx.debug_bounds("banner-dismiss").expect("dismiss is drawn");
    cx.simulate_click(centre(dismiss_bounds), Modifiers::none());
    assert_eq!((action.get(), dismissed.get()), (1, 1));
}

#[gpui::test]
fn the_buttons_are_tab_stops_that_fire_on_enter_and_space(cx: &mut TestAppContext) {
    let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (_, cx) = probe(cx, counting(&action, &dismissed));

    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(
        (action.get(), dismissed.get()),
        (2, 0),
        "first stop is the action"
    );

    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    assert_eq!(
        (action.get(), dismissed.get()),
        (2, 1),
        "second stop is dismiss"
    );

    cx.simulate_keystrokes("a");
    assert_eq!(
        (action.get(), dismissed.get()),
        (2, 1),
        "other keys do nothing"
    );
}

#[gpui::test]
fn the_rings_of_the_buttons_stand_off_them_with_grown_corners(cx: &mut TestAppContext) {
    use crate::controls::testing::{focus_first_tab_stop, ring_quad};
    use crate::focus_ring::REACH;

    let (action, dismissed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (_, cx) = probe(cx, counting(&action, &dismissed));
    let reach = px(REACH);
    focus_first_tab_stop(cx);
    for (selector, step) in [("banner-action", false), ("banner-dismiss", true)] {
        if step {
            cx.update(|window, cx| window.focus_next(cx));
            cx.run_until_parked();
        }
        let button = cx.debug_bounds(selector).expect(selector);
        let (ring, radius) = ring_quad(cx).expect("a ring round the focused button");
        assert_eq!(
            ring.origin,
            button.origin - gpui::point(reach, reach),
            "{selector}"
        );
        assert_eq!(
            ring.size,
            button.size + gpui::size(reach * 2., reach * 2.),
            "{selector}"
        );
        assert_eq!(radius, 6. + REACH, "{selector}");
    }
}

#[gpui::test]
fn a_banner_without_buttons_draws_none(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        Banner::new("b", BannerKind::Notice, "Dropped 12 lines").into_any_element()
    });
    assert!(cx.debug_bounds("banner-action").is_none());
    assert!(cx.debug_bounds("banner-dismiss").is_none());
}

#[test]
fn each_announcement_is_a_node_of_its_own() {
    let id: ElementId = "b".into();
    let (_, plain) = ids(&id, None);
    let (_, first) = ids(&id, Some(0));
    let (_, again) = ids(&id, Some(1));
    assert_ne!(first, again);
    assert_ne!(plain, first);
    assert_ne!(plain, again);
}

/// The buttons are children of the row, so a row that kept its id
/// keeps their nodes for assistive technology.
#[test]
fn a_new_announcement_keeps_the_row_and_so_the_nodes_of_the_buttons() {
    let id: ElementId = "b".into();
    for announcement in [None, Some(0), Some(1)] {
        let (row, message) = ids(&id, announcement);
        assert_eq!(row, id, "{announcement:?}");
        assert_ne!(message, row, "{announcement:?}");
    }
}

#[gpui::test]
fn a_new_announcement_keeps_the_focus_on_the_action(cx: &mut TestAppContext) {
    use crate::controls::testing::focus_first_tab_stop;

    let action = Rc::new(Cell::new(0));
    let count = Rc::new(Cell::new(0_u64));
    let (_, cx) = probe(cx, {
        let action = action.clone();
        let count = count.clone();
        move || {
            let action = action.clone();
            Banner::new("b", BannerKind::Error, "Could not save")
                .announcement(count.get())
                .action("Retry", move |_, _| action.set(action.get() + 1))
                .into_any_element()
        }
    });
    focus_first_tab_stop(cx);

    count.set(1);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    press(cx, "enter");

    assert_eq!(action.get(), 1, "the focus stayed on the action");
}
