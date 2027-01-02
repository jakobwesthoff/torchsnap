// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, TestAppContext};

use super::*;
use crate::controls::testing::{
    Count, bounds_around_focus, click, focus_first_tab_stop, press, ring_pixels, ring_quad, target,
};
use crate::test_support::{both_themes, laid_out_height, probe};
use torchsnap_ui_kit::tokens::Color;

fn counted(count: &Count) -> Button {
    let count = count.clone();
    Button::new("save", "Save").on_click(move |_, _| count.bump())
}

#[gpui::test]
fn each_size_takes_its_fixed_height(cx: &mut TestAppContext) {
    let regular = laid_out_height(cx, || Button::new("b", "Save").into_any_element());
    let small = laid_out_height(cx, || Button::new("b", "Save").small().into_any_element());
    assert_eq!(
        regular,
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
    assert_eq!(
        small,
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
}

#[gpui::test]
fn an_icon_button_is_a_square_of_its_height(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(Button::icon(
            "close",
            Icon::hero("x-mark").size(crate::theme::IconStep::Sm),
            "Close",
        ))
    });
    let bounds = cx.debug_bounds("target").expect("laid out");
    assert_eq!(
        f32::from(bounds.size.width),
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
    assert_eq!(
        f32::from(bounds.size.height),
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
}

fn copy_with_icon() -> Button {
    Button::with_icon(
        "copy",
        Icon::hero("clipboard-document").size(crate::theme::IconStep::Sm),
        "Copy",
    )
}

#[test]
fn a_button_with_an_icon_is_named_by_its_label() {
    assert_eq!(
        copy_with_icon().accessible(),
        &Accessible::labelled(Role::Button, "Copy")
    );
}

/// The icon opens the button at its padding, keeps its height, and the
/// label follows it.
#[gpui::test]
fn the_icon_sits_before_the_label_at_the_padding(cx: &mut TestAppContext) {
    let plain = probe(cx, || target(Button::new("copy", "Copy").small())).1;
    let plain = plain.debug_bounds("target").expect("laid out");
    let (_, cx) = probe(cx, || target(copy_with_icon().small()));
    let button = cx.debug_bounds("target").expect("laid out");
    let icon = cx
        .debug_bounds("heroicons/clipboard-document.svg")
        .expect("the icon is drawn");
    assert_eq!(f32::from(icon.left() - button.left()), 10.0);
    assert_eq!(button.size.height, plain.size.height);
    assert!(
        button.size.width > plain.size.width + icon.size.width,
        "the label follows the icon"
    );
}

#[gpui::test]
fn a_click_runs_the_handler_once(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || target(counted(&count))
    });
    click(cx);
    assert_eq!(count.get(), 1);
}

#[gpui::test]
fn enter_and_space_run_the_handler_on_the_focused_button(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || target(counted(&count))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(count.get(), 1);
    press(cx, "space");
    assert_eq!(count.get(), 2);
}

#[gpui::test]
fn a_disabled_button_runs_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || target(counted(&count).disabled(true))
    });
    click(cx);
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || Button::new("b", "Save").disabled(true).into_any_element(),
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
fn the_button_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(|| Button::new("b", "Save").into_any_element(), 1);
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn the_focus_ring_stands_off_the_button_and_follows_its_corners(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
    let button = cx.debug_bounds("target").expect("laid out");
    assert!(ring_quad(cx).is_none(), "no ring before the focus");
    focus_first_tab_stop(cx);
    let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
    let reach = px(4.);
    assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
    assert_eq!(radius, 6. + 4., "the button's corners grown by the reach");
}

#[gpui::test]
fn a_click_shows_no_ring_and_a_click_elsewhere_removes_it(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
    click(cx);
    assert!(ring_quad(cx).is_none(), "a pointer focus shows no ring");
    focus_first_tab_stop(cx);
    assert!(ring_quad(cx).is_some());
    cx.simulate_click(gpui::point(px(1.), px(1.)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(ring_quad(cx).is_none(), "the pointer takes the ring away");
}

#[gpui::test]
fn the_ring_of_an_outline_button_stands_off_its_border(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(Button::new("b", "Save").kind(ButtonKind::Outline))
    });
    let button = cx.debug_bounds("target").expect("laid out");
    focus_first_tab_stop(cx);
    let (ring, _) = ring_quad(cx).expect("a ring after Tab");
    let reach = px(4.);
    assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
}

#[gpui::test]
fn the_focus_ring_leaves_a_hugging_button_where_and_as_big_as_it_was(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
    let (before, after) = bounds_around_focus(cx, &["target"]);
    assert_eq!(before, after);
}

#[gpui::test]
fn a_tracked_handle_focuses_the_button_and_enter_runs_it(cx: &mut TestAppContext) {
    let count = Count::default();
    let handle = cx.update(|cx| cx.focus_handle());
    let (_, cx) = probe(cx, {
        let (count, handle) = (count.clone(), handle.clone());
        move || target(counted(&count).track_focus(&handle))
    });
    cx.update(|window, cx| window.focus(&handle, cx));
    assert!(cx.update(|window, _| handle.is_focused(window)));
    press(cx, "enter");
    assert_eq!(count.get(), 1);
    // Tab reaches the same button, so the handle is a tab stop.
    cx.update(|window, cx| window.blur(cx));
    focus_first_tab_stop(cx);
    assert!(cx.update(|window, _| handle.is_focused(window)));
}

#[gpui::test]
fn a_disabled_button_leaves_its_tracked_handle_unattached(cx: &mut TestAppContext) {
    let count = Count::default();
    let handle = cx.update(|cx| cx.focus_handle());
    let (_, cx) = probe(cx, {
        let (count, handle) = (count.clone(), handle.clone());
        move || target(counted(&count).track_focus(&handle).disabled(true))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(count.get(), 0);
    assert!(!cx.update(|window, _| handle.is_focused(window)));
}

#[test]
fn an_aria_label_replaces_the_visible_text_as_the_name() {
    let uninstall = Button::new("u", "Uninstall").aria_label("Uninstall Bangs");
    assert_eq!(
        uninstall.accessible(),
        &Accessible::labelled(Role::Button, "Uninstall Bangs")
    );
}

#[test]
fn a_description_keeps_the_name_and_survives_a_rename() {
    let undo = Button::new("u", "Undo")
        .aria_description("Takes the change back")
        .aria_label("Undo the change to Bangs");
    assert_eq!(
        undo.accessible(),
        &Accessible::labelled(Role::Button, "Undo the change to Bangs")
            .described("Takes the change back")
    );
}

#[test]
fn a_text_button_is_named_by_its_text_and_an_icon_button_by_its_label() {
    let text = Button::new("save", "Save");
    assert_eq!(
        text.accessible(),
        &Accessible::labelled(Role::Button, "Save")
    );
    let icon = Button::icon("close", Icon::emoji("x"), "Close");
    assert_eq!(
        icon.accessible(),
        &Accessible::labelled(Role::Button, "Close")
    );
}

/// The strengths of the danger fill's washes, which no picture reaches
/// (the hover and the pressed state).
#[test]
fn a_danger_button_darkens_by_washes_of_its_fill() {
    for theme in both_themes() {
        let p = theme.colors;
        let (text, rest, hover, pressed) = kind_colours(ButtonKind::Filled(Scale::Danger), &theme);
        assert_eq!(text, p.on_accent);
        assert_eq!(rest, Some(p.danger));
        assert_eq!(hover, p.danger.opacity(0.9));
        assert_eq!(pressed, p.danger.opacity(0.8));
    }
}

#[test]
fn an_accent_button_takes_step_10_under_the_pointer_and_pressed() {
    for theme in both_themes() {
        let p = theme.colors;
        assert_eq!(
            kind_colours(ButtonKind::Filled(Scale::Accent), &theme),
            (p.on_accent, Some(p.accent), p.accent_hover, p.accent_hover)
        );
    }
}

/// Every scale but the danger one follows the kit's spec: step 9 at rest
/// with the scale's contrast colour as text, step 10 under the pointer and
/// pressed.
#[test]
fn a_filled_button_of_any_scale_sits_on_step_9_and_turns_to_step_10() {
    use torchsnap_ui_kit::tokens::Step;
    for theme in both_themes() {
        for scale in [Scale::Neutral, Scale::Warning, Scale::Success, Scale::Info] {
            let at = |step| style::colour(scale.step(Step::of(step)), &theme);
            let ink = style::colour(Color::Contrast(scale), &theme);
            assert_eq!(
                kind_colours(ButtonKind::Filled(scale), &theme),
                (ink, Some(at(9)), at(10), at(10)),
                "{scale:?}"
            );
        }
    }
}

#[test]
fn a_tinted_button_takes_the_pale_steps_of_its_scale() {
    use torchsnap_ui_kit::tokens::Step;
    for theme in both_themes() {
        for scale in [Scale::Accent, Scale::Neutral, Scale::Danger] {
            let kind = ButtonKind::Tinted(scale);
            let at = |step| style::colour(scale.step(Step::of(step)), &theme);
            assert_eq!(
                kind_colours(kind, &theme),
                (at(11), Some(at(3)), at(4), at(5)),
                "{scale:?}"
            );
            assert_eq!(kind_border(kind, &theme), Some(at(7)), "{scale:?}");
        }
    }
}

#[test]
fn only_the_outline_and_the_tinted_kinds_have_a_border() {
    for theme in both_themes() {
        assert_eq!(
            kind_border(ButtonKind::Outline, &theme),
            Some(theme.colors.border)
        );
        for kind in [ButtonKind::Quiet, ButtonKind::Filled(Scale::Accent)] {
            assert_eq!(kind_border(kind, &theme), None, "{kind:?}");
        }
    }
}

#[gpui::test]
fn the_ring_of_a_tinted_button_stands_off_its_border(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(Button::new("b", "Save").kind(ButtonKind::Tinted(Scale::Accent)))
    });
    let button = cx.debug_bounds("target").expect("laid out");
    focus_first_tab_stop(cx);
    let (ring, _) = ring_quad(cx).expect("a ring after Tab");
    let reach = px(4.);
    assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
}

#[test]
fn the_unfilled_kinds_take_theme_colours_without_washes() {
    for theme in both_themes() {
        let p = theme.colors;
        assert_eq!(
            kind_colours(ButtonKind::Quiet, &theme),
            (p.text_secondary, None, p.hover, p.active)
        );
        assert_eq!(
            kind_colours(ButtonKind::Outline, &theme),
            (p.text, None, p.hover, p.active)
        );
    }
}

/// The host's buttons are quiet unless a call site asks for more, where
/// the kit's own default is the outline.
#[test]
fn a_host_button_is_quiet_by_default() {
    let button = Button::new("b", "Save");
    assert_eq!(button.kind, ButtonKind::Quiet);
    assert_ne!(button.kind, ButtonKind::default());
}

// =========================================================
// Window controls
// =========================================================

fn window_close(count: &Count) -> Button {
    let count = count.clone();
    Button::icon("window-close", Icon::hero("x-mark"), "Close")
        .small()
        .window_control()
        .on_click(move |_, _| count.bump())
}

/// `window_close` in a box that keeps its size and that the tests find.
fn probed_close(count: &Count) -> gpui::Div {
    gpui::div()
        .flex_none()
        .debug_selector(|| "window-close-probe".into())
        .child(window_close(count))
}

/// Tab passes over a drawn window button to the next control (ADR 155),
/// while a click still runs it.
#[gpui::test]
fn a_window_control_is_no_tab_stop_but_runs_on_a_click(cx: &mut TestAppContext) {
    let closed = Count::default();
    let saved = Count::default();
    let (_, cx) = probe(cx, {
        let closed = closed.clone();
        let saved = saved.clone();
        move || {
            crate::flex::h_flex()
                .child(probed_close(&closed))
                .child(target(counted(&saved)))
                .into_any_element()
        }
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!((closed.get(), saved.get()), (0, 1));
    click(cx);
    assert_eq!(saved.get(), 2);
    crate::controls::testing::click_selector(cx, "window-close-probe");
    assert_eq!(closed.get(), 1);
}

/// A window button has no fill until the pointer is on it, and then the
/// accent's step 4.
#[gpui::test]
fn a_window_control_takes_the_soft_accent_only_under_the_pointer(cx: &mut TestAppContext) {
    use crate::test_support::ring::fill_colour;

    let (_, cx) = probe(cx, || {
        crate::flex::h_flex()
            .child(probed_close(&Count::default()))
            .into_any_element()
    });
    let soft_accent = cx.update(|_, cx| {
        style::colour(
            Color::Accent(torchsnap_ui_kit::tokens::Step::of(4)),
            &crate::theme::Theme::of(cx),
        )
    });
    let button = cx
        .debug_bounds("window-close-probe")
        .expect("the button is laid out");
    // The test window's pointer starts at its top-left corner, where the
    // button sits, so it moves away first.
    let away = button.bottom_right() + gpui::point(px(40.), px(40.));
    cx.simulate_mouse_move(away, None, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(fill_colour(cx, "window-close-probe"), None);
    cx.simulate_mouse_move(button.center(), None, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(fill_colour(cx, "window-close-probe"), Some(soft_accent));
}

#[test]
fn a_window_control_keeps_its_label() {
    assert_eq!(
        window_close(&Count::default()).accessible(),
        &Accessible::labelled(Role::Button, "Close")
    );
}
