// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{Bounds, Context, Modifiers, Pixels, Render, TestAppContext, VisualTestContext, point};

use super::*;
use crate::actions::{FocusNext, FocusPrev, focus_keys, move_focus};
use crate::controls::button::Button;
use crate::controls::testing::{
    click, click_selector, focus_first_tab_stop, press, ring_pixels, target,
};
use crate::test_support::probe;

#[test]
fn the_trigger_shows_its_placeholder_in_the_placeholder_colour() {
    for palette in [theme::Colors::light(), theme::Colors::dark()] {
        assert_eq!(trigger_colour(true, &palette), palette.placeholder);
        assert_eq!(trigger_colour(false, &palette), palette.text);
    }
}

fn options(count: usize) -> Vec<SelectOption> {
    (0..count)
        .map(|index| SelectOption::new(format!("v{index}"), format!("Option {index}")))
        .collect()
}

/// What a select reported, one entry per call.
type Reports = Rc<RefCell<Vec<Vec<String>>>>;

fn reports() -> Reports {
    Rc::default()
}

fn recorded(values: &[SharedString]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

fn single(count: usize, selected: Option<&str>, reports: &Reports) -> Select {
    let reports = reports.clone();
    Select::new(
        "level",
        "Level",
        options(count),
        selected.map(|value| value.to_string().into()),
    )
    .placeholder("Any level")
    .on_change(move |value, _, _| reports.borrow_mut().push(vec![value.to_string()]))
}

fn multi(count: usize, selected: &[&str], reports: &Reports) -> Select {
    let reports = reports.clone();
    Select::multi(
        "levels",
        "Levels",
        options(count),
        selected
            .iter()
            .map(|value| value.to_string().into())
            .collect(),
    )
    .on_change_multi(move |values, _, _| reports.borrow_mut().push(recorded(values)))
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("popover-content").is_some()
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

fn row(cx: &mut VisualTestContext, index: usize) {
    let selector: &'static str = Box::leak(format!("select-option-{index}").into_boxed_str());
    click_selector(cx, selector);
}

#[gpui::test]
fn only_an_option_with_a_dot_draws_one_before_its_label(cx: &mut TestAppContext) {
    let palette = theme::Colors::light();
    let (_, cx) = probe(cx, move || {
        let mut options = options(3);
        options[1] = options[1].clone().dot(palette.accent);
        target(Select::new("level", "Level", options, None).default_open(true))
    });
    assert!(cx.debug_bounds("select-option-dot-0").is_none());
    let dot = bounds(cx, "select-option-dot-1");
    let label_row = bounds(cx, "select-option-1");
    assert_eq!(f32::from(dot.size.width), Select::DOT);
    assert_eq!(f32::from(dot.size.height), Select::DOT);
    assert!(dot.left() >= label_row.left() && dot.right() <= label_row.right());
    assert!(cx.debug_bounds("select-option-dot-2").is_none());
}

#[gpui::test]
fn the_closed_control_is_as_high_as_a_button_of_its_size_and_draws_no_list(
    cx: &mut TestAppContext,
) {
    let metrics = crate::theme::Metrics::standard();
    for (size, expected) in [
        (ButtonSize::Small, metrics.control_sm),
        (ButtonSize::Regular, metrics.control_lg),
    ] {
        let (_, cx) = probe(cx, move || {
            target(single(3, None, &reports()).with_size(size))
        });
        assert_eq!(
            f32::from(bounds(cx, "select-trigger").size.height),
            f32::from(expected),
            "{size:?}"
        );
        assert!(!is_open(cx));
    }
}

#[gpui::test]
fn a_select_is_small_unless_told_otherwise(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(single(3, None, &reports())));
    assert_eq!(
        f32::from(bounds(cx, "select-trigger").size.height),
        f32::from(Button::height(
            ButtonSize::Small,
            &crate::theme::Metrics::standard()
        ))
    );
}

#[gpui::test]
fn the_visible_box_is_as_wide_as_the_width_it_is_given(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(single(3, None, &reports()).width(260.)));
    let trigger = bounds(cx, "select-trigger");
    assert_eq!(f32::from(trigger.size.width), 260.0);
    let border = crate::controls::testing::border_colour(cx, "select-trigger");
    assert_eq!(
        border,
        Some(cx.update(|_, cx| crate::theme::palette(cx).border_input)),
        "the trigger itself carries the border, with no slot round it"
    );
}

#[gpui::test]
fn a_click_opens_the_list_and_a_second_click_closes_it(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(single(3, None, &reports())));
    click(cx);
    assert!(is_open(cx));
    click(cx);
    assert!(!is_open(cx));
}

#[gpui::test]
fn the_open_list_is_as_high_as_its_rows_and_scrolls_beyond_the_cap(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(single(3, None, &reports()).default_open(true))
    });
    assert_eq!(
        f32::from(bounds(cx, "popover-content").size.height),
        Select::list_height(3)
    );
    assert_eq!(
        f32::from(bounds(cx, "select-option-1").size.height),
        Select::ROW_HEIGHT
    );

    let (_, cx) = probe(cx, || {
        target(single(30, None, &reports()).default_open(true))
    });
    assert_eq!(
        f32::from(bounds(cx, "popover-content").size.height),
        Select::list_height(Select::MAX_VISIBLE_ROWS)
    );
}

#[gpui::test]
fn the_list_is_as_wide_as_the_control(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(single(3, None, &reports()).width(260.).default_open(true))
    });
    assert_eq!(f32::from(bounds(cx, "select-trigger").size.width), 260.0);
    assert_eq!(f32::from(bounds(cx, "popover-content").size.width), 260.0);
}

#[gpui::test]
fn choosing_a_row_reports_its_value_once_and_closes_the_list(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, None, &seen))
    });
    click(cx);
    row(cx, 2);
    assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
    assert!(!is_open(cx));
}

#[gpui::test]
fn choosing_the_shown_row_reports_nothing_and_closes_the_list(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, Some("v1"), &seen))
    });
    click(cx);
    row(cx, 1);
    assert!(seen.borrow().is_empty());
    assert!(!is_open(cx));
}

#[gpui::test]
fn a_multi_select_toggles_rows_in_option_order_and_stays_open(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(multi(4, &["v3"], &seen))
    });
    click(cx);
    row(cx, 1);
    row(cx, 3);
    assert_eq!(
        *seen.borrow(),
        [
            vec!["v1".to_string(), "v3".to_string()],
            Vec::<String>::new()
        ]
    );
    assert!(is_open(cx));
}

#[gpui::test]
fn down_opens_a_closed_list_on_the_first_row(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, None, &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    assert!(is_open(cx));
    press(cx, "enter");
    assert_eq!(*seen.borrow(), [vec!["v0".to_string()]]);
}

#[gpui::test]
fn arrows_move_the_highlight_and_enter_chooses_it(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(4, None, &seen))
    });
    focus_first_tab_stop(cx);
    // The first Down opens the list on row 0.
    for _ in 0..4 {
        press(cx, "down");
    }
    press(cx, "up");
    press(cx, "enter");
    assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
    assert!(!is_open(cx));
}

#[gpui::test]
fn the_list_opens_with_the_selected_row_highlighted(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(4, Some("v2"), &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert!(is_open(cx));
    press(cx, "down");
    press(cx, "enter");
    assert_eq!(*seen.borrow(), [vec!["v3".to_string()]]);
}

#[gpui::test]
fn home_and_end_jump_to_the_first_and_last_row(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(30, None, &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    press(cx, "end");
    press(cx, "enter");
    press(cx, "down");
    press(cx, "home");
    press(cx, "enter");
    assert_eq!(
        *seen.borrow(),
        [vec!["v29".to_string()], vec!["v0".to_string()]]
    );
}

#[gpui::test]
fn the_highlight_scrolls_into_view(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(single(30, None, &reports())));
    focus_first_tab_stop(cx);
    press(cx, "down");
    press(cx, "end");
    cx.run_until_parked();
    let list = bounds(cx, "popover-content");
    let last = bounds(cx, "select-option-29");
    assert!(last.bottom() <= list.bottom(), "{last:?} in {list:?}");
    assert!(last.top() >= list.top(), "{last:?} in {list:?}");
}

#[gpui::test]
fn the_pointer_moves_the_highlight(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(4, None, &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    let hovered = bounds(cx, "select-option-2");
    cx.simulate_mouse_move(hovered.center(), None, Modifiers::none());
    press(cx, "enter");
    assert_eq!(*seen.borrow(), [vec!["v2".to_string()]]);
}

#[gpui::test]
fn a_multi_select_toggles_the_highlighted_row_on_enter_and_space(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(multi(3, &[], &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    press(cx, "enter");
    press(cx, "down");
    press(cx, "space");
    assert_eq!(
        *seen.borrow(),
        [vec!["v0".to_string()], vec!["v1".to_string()]]
    );
    assert!(is_open(cx));
}

#[gpui::test]
fn escape_closes_the_list_without_a_report(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, None, &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    assert!(is_open(cx));
    press(cx, "escape");
    assert!(!is_open(cx));
    assert!(seen.borrow().is_empty());
}

// =========================================================
// Focus leaves the control
// =========================================================

/// A window like the app's: Tab moves from a button over the select
/// to another button, and the root keeps focus.
struct Around {
    root: FocusHandle,
    disabled: bool,
    multi: bool,
}

impl Render for Around {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let select = if self.multi {
            multi(3, &[], &reports())
        } else {
            single(3, None, &reports())
        };
        div()
            .key_context("Around")
            .track_focus(&self.root)
            .w(px(680.))
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
            .child(Button::new("before", "Before"))
            .child(target(select.disabled(self.disabled)))
            .child(Button::new("after", "After"))
    }
}

/// An activated window over [`Around`] with focus on the select.
fn around(
    multi: bool,
    cx: &mut TestAppContext,
) -> (Entity<Around>, FocusHandle, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(focus_keys("Around").bindings(gpui::OperatingSystem::Mac)));
    let (view, cx) = cx.add_window_view(|_, cx| Around {
        root: cx.focus_handle(),
        disabled: false,
        multi,
    });
    // GPUI reports focus changes only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|window, cx| window.focus_next(cx));
    }
    cx.run_until_parked();
    let trigger = cx
        .update(|window, cx| window.focused(cx))
        .expect("the select has focus");
    (view, trigger, cx)
}

#[gpui::test]
fn tab_closes_the_open_list_and_moves_on(cx: &mut TestAppContext) {
    let (_, trigger, cx) = around(false, cx);
    press(cx, "down");
    assert!(is_open(cx));

    cx.simulate_keystrokes("tab");
    cx.run_until_parked();

    assert!(!is_open(cx), "the list left with the focus");
    let now = cx.update(|window, cx| window.focused(cx));
    assert!(now.is_some() && now != Some(trigger), "focus moved on");
}

#[gpui::test]
fn shift_tab_closes_the_open_list_too(cx: &mut TestAppContext) {
    let (_, trigger, cx) = around(false, cx);
    press(cx, "down");
    assert!(is_open(cx));

    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();

    assert!(!is_open(cx));
    let now = cx.update(|window, cx| window.focused(cx));
    assert!(now.is_some() && now != Some(trigger));
}

#[gpui::test]
fn moving_focus_by_program_closes_the_open_list(cx: &mut TestAppContext) {
    let (view, _, cx) = around(false, cx);
    press(cx, "down");
    assert!(is_open(cx));
    let root = view.read_with(cx, |around, _| around.root.clone());

    cx.update(|window, cx| window.focus(&root, cx));
    cx.run_until_parked();

    assert!(!is_open(cx));
}

#[gpui::test]
fn a_window_that_loses_activity_closes_the_open_list(cx: &mut TestAppContext) {
    let (_, _, cx) = around(false, cx);
    press(cx, "down");
    assert!(is_open(cx));

    cx.deactivate_window();
    cx.run_until_parked();

    assert!(!is_open(cx));
}

#[gpui::test]
fn choosing_rows_of_a_multi_select_keeps_the_list_open_and_the_focus(cx: &mut TestAppContext) {
    let (_, trigger, cx) = around(true, cx);
    press(cx, "down");
    assert!(is_open(cx));

    row(cx, 0);
    row(cx, 1);

    assert!(is_open(cx), "a click on a row does not take the focus");
    assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(trigger));
}

#[gpui::test]
fn enabling_a_select_again_does_not_reopen_its_list(cx: &mut TestAppContext) {
    let (view, _, cx) = around(false, cx);
    press(cx, "down");
    assert!(is_open(cx));

    for disabled in [true, false] {
        view.update(cx, |around, cx| {
            around.disabled = disabled;
            cx.notify();
        });
        cx.run_until_parked();
    }

    assert!(!is_open(cx), "the list stayed closed after the disable");
}

#[gpui::test]
fn a_click_outside_closes_the_list_without_a_report(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, None, &seen))
    });
    click(cx);
    cx.simulate_click(point(gpui::px(900.), gpui::px(700.)), Modifiers::default());
    assert!(!is_open(cx));
    assert!(seen.borrow().is_empty());
}

#[gpui::test]
fn an_empty_list_opens_and_chooses_nothing(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(0, None, &seen))
    });
    focus_first_tab_stop(cx);
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    assert!(seen.borrow().is_empty());
}

#[gpui::test]
fn a_disabled_select_neither_opens_nor_takes_focus(cx: &mut TestAppContext) {
    let seen = reports();
    let (_, cx) = probe(cx, {
        let seen = seen.clone();
        move || target(single(3, None, &seen).disabled(true))
    });
    click(cx);
    focus_first_tab_stop(cx);
    press(cx, "down");
    press(cx, "enter");
    assert!(!is_open(cx));
    assert!(seen.borrow().is_empty());
    let (before, after) = ring_pixels(
        || {
            Select::new("level", "Level", options(3), None)
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[gpui::test]
fn a_disabled_select_never_shows_an_open_list(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        target(
            single(3, None, &reports())
                .disabled(true)
                .default_open(true),
        )
    });
    assert!(!is_open(cx));
}

#[test]
fn the_select_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || Select::new("level", "Level", options(3), None).into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn the_ring_stands_off_the_box_by_the_reach(cx: &mut TestAppContext) {
    use crate::controls::testing::ring_quad;
    use crate::focus_ring::REACH;

    for size in [ButtonSize::Small, ButtonSize::Regular] {
        let (_, cx) = probe(cx, move || {
            target(Select::new("level", "Level", options(3), None).with_size(size))
        });
        let trigger = cx.debug_bounds("select-trigger").expect("laid out");
        focus_first_tab_stop(cx);
        let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
        let reach = px(REACH);
        assert_eq!(ring.origin, trigger.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, trigger.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(
            radius,
            f32::from(crate::theme::Metrics::standard().radius_md) + REACH
        );
    }
}

#[test]
fn the_select_has_the_combo_box_role_and_the_given_label() {
    let select = Select::new("s", "Level", options(2), None);
    assert_eq!(
        select.accessible(),
        &Accessible::labelled(Role::ComboBox, "Level")
    );
}

#[test]
fn the_open_list_is_a_list_box_named_like_the_select() {
    assert_eq!(
        list_accessible(Some(&"Level".into())),
        Accessible::labelled(Role::ListBox, "Level")
    );
    assert_eq!(list_accessible(None), Accessible::new(Role::ListBox));
}

#[test]
fn an_option_is_a_list_box_option_named_by_its_label_that_knows_its_place() {
    assert_eq!(
        option_accessible(&"Warnings".into(), 1, 4),
        Accessible::labelled(Role::ListBoxOption, "Warnings").in_set(2, 4)
    );
}

#[test]
fn a_chosen_option_is_the_value_of_the_select_and_no_choice_has_none() {
    let options = options(3);
    let chosen = chosen_text(&options, &["v1".into()], None);
    assert_eq!(chosen.as_deref(), Some("Option 1"));
    assert_eq!(chosen_text(&options, &[], None), None);
}

/// A window whose select can change its id, to see keyed state go.
struct Rekeyed {
    id: &'static str,
    renders: Rc<Cell<usize>>,
}

impl Render for Rekeyed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        target(Select::new(self.id, "Level", options(3), None))
    }
}

#[gpui::test]
fn the_open_state_survives_a_rerender_and_is_gone_under_a_new_id(cx: &mut TestAppContext) {
    let renders = Rc::new(Cell::new(0));
    let (view, cx) = cx.add_window_view(|_, _| Rekeyed {
        id: "first",
        renders: renders.clone(),
    });
    // The window is not a probe card, so `target` stretches to the
    // window's height and its centre misses the control.
    click_selector(cx, "select-trigger");
    assert!(is_open(cx));

    let before = renders.get();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(renders.get() > before);
    assert!(is_open(cx));

    view.update(cx, |view, cx| {
        view.id = "second";
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!is_open(cx));
}

/// A window with the select at the bottom edge.
struct AtBottom {
    count: usize,
}

impl Render for AtBottom {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let top = f32::from(window.viewport_size().height)
            - f32::from(crate::theme::Metrics::standard().control_sm)
            - 4.0;
        div().size_full().child(
            div()
                .absolute()
                .top(px(top))
                .left(px(20.))
                .child(single(self.count, None, &reports()).default_open(true)),
        )
    }
}

#[gpui::test]
fn a_select_at_the_bottom_opens_its_list_above_inside_the_window(cx: &mut TestAppContext) {
    for count in [3, 30] {
        let (_, cx) = cx.add_window_view(|_, _| AtBottom { count });
        cx.run_until_parked();
        let (list, trigger) = (bounds(cx, "popover-content"), bounds(cx, "select-trigger"));
        let height = cx.update(|window, _| window.viewport_size().height);
        assert!(list.bottom() <= trigger.top(), "{list:?} over {trigger:?}");
        assert!(list.top() >= gpui::px(0.));
        assert!(list.bottom() <= height);
    }
}
