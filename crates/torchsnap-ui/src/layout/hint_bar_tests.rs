// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, Entity, Modifiers as GpuiModifiers, Pixels, Render, TestAppContext,
    VisualTestContext, actions, point,
};

use super::*;
use crate::keys::{KeySystem, Modifiers, PhysicalKey};
use crate::test_support::{laid_out_height, probe};
use gpui::OperatingSystem::{Linux, Mac};

/// An action that carries which hint ran it.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = hint_bar_tests, no_json)]
struct Pick(usize);

actions!(hint_bar_tests, [Other]);

fn item(modifiers: Modifiers, key: &str, label: &str) -> HintItem {
    let key = PhysicalKey::from_name(key).unwrap_or_else(|| panic!("{key} names a key"));
    HintItem::new(Combo::new(modifiers, key), label.to_owned())
}

fn open() -> HintItem {
    item(Modifiers::NONE, "Enter", "Open")
}

fn many() -> (HintItem, Vec<HintItem>) {
    (
        item(Modifiers::NONE, "Enter", "Safari"),
        vec![
            item(Modifiers::COMMAND, "C", "Copy"),
            item(Modifiers::COMMAND, "R", "Reveal in Finder"),
            item(Modifiers::COMMAND, "Backspace", "Delete"),
            item(Modifiers::COMMAND, "Comma", "Open settings"),
        ],
    )
}

fn bar_in_420(primary: HintItem, others: Vec<HintItem>) -> impl Fn() -> gpui::AnyElement {
    move || {
        div()
            .w(px(420.))
            .child(HintBar::new("bar", Some(primary.clone()), others.clone()))
            .into_any_element()
    }
}

#[gpui::test]
fn the_hints_bar_has_its_fixed_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        HintBar::new(
            "bar",
            Some(open()),
            vec![item(Modifiers::COMMAND, "R", "Reveal")],
        )
        .into_any_element()
    });
    assert_eq!(height, HintBar::HEIGHT);
}

/// A label wider than the whole bar is cut and never makes the bar taller.
#[gpui::test]
fn a_label_of_any_length_keeps_the_bar_at_its_height(cx: &mut TestAppContext) {
    let long = "Open the selected document in the editor that was used last".repeat(3);
    let height = laid_out_height(
        cx,
        bar_in_420(
            item(Modifiers::NONE, "Enter", &long),
            vec![item(Modifiers::COMMAND, "C", &long)],
        ),
    );
    assert_eq!(height, HintBar::HEIGHT);
}

#[gpui::test]
fn a_bar_without_primary_hint_has_the_same_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        HintBar::new("bar", None, vec![item(Modifiers::COMMAND, "C", "Copy")]).into_any_element()
    });
    assert_eq!(height, HintBar::HEIGHT);
}

#[gpui::test]
fn the_error_line_shows_its_full_text_as_a_tooltip_on_hover(cx: &mut TestAppContext) {
    let (bounds, cx) = probe(cx, || {
        HintBar::error("bar", "Safari failed: no such file or directory").into_any_element()
    });
    assert!(cx.debug_bounds("tooltip").is_none());

    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip").is_some(), "no tooltip on hover");
}

#[test]
fn a_hint_is_a_group_that_names_its_key_and_its_action() {
    assert_eq!(
        open().accessible(Mac),
        Accessible::labelled(Role::Group, "Return, Open")
    );
    assert_eq!(
        item(Modifiers::COMMAND, "C", "Copy").accessible(Mac),
        Accessible::labelled(Role::Group, "Command C, Copy")
    );
}

#[test]
fn a_hint_on_linux_names_its_keys_in_the_words_of_linux() {
    let delete = item(Modifiers::CONTROL, "Backspace", "Delete");
    assert_eq!(
        delete.accessible(Linux),
        Accessible::labelled(Role::Group, "Control Backspace, Delete")
    );
    assert_eq!(Face::of(&delete, Linux).caps, [["Ctrl", "⌫"]]);
    assert_eq!(Face::of(&delete, Mac).caps, [["⌃", "⌫"]]);
}

/// The width of the bar's primary hint, Cmd+C, with the keys bound for
/// `os`.
fn copy_hint_width(os: OperatingSystem, cx: &mut TestAppContext) -> Pixels {
    cx.update(|cx| cx.set_global(KeySystem(os)));
    let (_, cx) = probe(cx, || {
        HintBar::new(
            "bar",
            Some(item(Modifiers::COMMAND, "C", "Copy")),
            Vec::new(),
        )
        .into_any_element()
    });
    cx.debug_bounds("bar-primary")
        .expect("the primary hint")
        .size
        .width
}

#[gpui::test]
fn the_bar_shows_the_keys_of_the_system_they_are_bound_for(cx: &mut TestAppContext) {
    // `⌘` on macOS, `Super` on Linux: the wider caps show the global is read.
    assert!(copy_hint_width(Linux, cx) > copy_hint_width(Mac, cx));
}

#[test]
fn the_hints_bar_is_a_status_that_lists_every_hint() {
    let items = [open(), item(Modifiers::COMMAND, "C", "Copy")];
    assert_eq!(
        hints_accessible(items.iter(), Mac),
        Accessible::labelled(Role::Status, "Return, Open. Command C, Copy")
    );
}

#[test]
fn the_error_line_is_an_alert_that_carries_the_whole_message() {
    let message: SharedString = "Safari failed: no such file or directory".into();
    assert_eq!(
        line_accessible(LineLevel::Error, &message),
        Accessible::labelled(Role::Alert, message)
    );
}

#[test]
fn the_warning_line_is_a_status_that_carries_the_whole_message() {
    let message: SharedString = "Changed, press again".into();
    assert_eq!(
        line_accessible(LineLevel::Warning, &message),
        Accessible::labelled(Role::Status, message)
    );
}

#[test]
fn a_warning_has_the_warning_icon_and_text_in_the_body_colour() {
    let palette = crate::theme::Colors::light();
    assert_eq!(
        line_colours(LineLevel::Warning, &palette),
        (palette.warning, palette.text)
    );
    assert_eq!(
        line_colours(LineLevel::Error, &palette),
        (palette.danger_text, palette.danger_text)
    );
}

#[gpui::test]
fn the_warning_bar_has_the_same_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        HintBar::warning("bar", "Changed, press again").into_any_element()
    });
    assert_eq!(height, HintBar::HEIGHT);
}

#[gpui::test]
fn the_error_bar_has_the_same_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        HintBar::error("bar", "Safari failed: no such file").into_any_element()
    });
    assert_eq!(height, HintBar::HEIGHT);
}

#[gpui::test]
fn two_bars_name_their_hints_by_their_own_ids(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        div()
            .w(px(420.))
            .child(HintBar::new("first", Some(open()), vec![]))
            .child(HintBar::new("second", Some(open()), vec![]))
            .into_any_element()
    });
    assert!(cx.debug_bounds("first-primary").is_some());
    assert!(cx.debug_bounds("second-primary").is_some());
}

// =========================================================
// Several key combinations and the flowing bar
// =========================================================

fn two_keys() -> HintItem {
    open().also(Combo::new(Modifiers::NONE, PhysicalKey::Escape))
}

#[test]
fn a_hint_with_two_combinations_names_both() {
    assert_eq!(
        two_keys().accessible(Mac),
        Accessible::labelled(Role::Group, "Return and Escape, Open")
    );
    assert_eq!(two_keys().combos.len(), 2);
    assert_eq!(
        HintItem::keys(Vec::new(), "Nothing").accessible(Mac),
        Accessible::labelled(Role::Group, ", Nothing")
    );
}

#[test]
fn the_status_of_a_bar_lists_every_hint_in_order() {
    let items = [open(), item(Modifiers::COMMAND, "C", "Copy")];
    assert_eq!(
        hints_accessible(&items, Mac),
        Accessible::labelled(Role::Status, "Return, Open. Command C, Copy")
    );
    assert_eq!(
        hints_accessible(&[], Mac),
        Accessible::labelled(Role::Status, "")
    );
}

#[gpui::test]
fn a_flowing_bar_has_the_height_of_two_lines_whatever_the_hints(cx: &mut TestAppContext) {
    for count in [0, 1, 4] {
        let height = laid_out_height(cx, move || {
            let items = (0..count)
                .map(|n| item(Modifiers::COMMAND, "C", &format!("Hint {n}")))
                .collect();
            HintBar::flow("flow", items).into_any_element()
        });
        assert_eq!(height, HintBar::FLOW_HEIGHT, "{count} hints");
    }
}

#[test]
fn the_flowing_height_is_two_lines_of_key_caps_in_8_points_of_padding() {
    assert_eq!(HintBar::FLOW_HEIGHT, 1. + 8. + 2. * 20. + 4. + 8.);
}

#[gpui::test]
fn a_flowing_bar_names_a_hint_by_its_slot_or_else_its_position(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        HintBar::flow(
            "flow",
            vec![open().slot(7), item(Modifiers::COMMAND, "C", "Copy")],
        )
        .into_any_element()
    });
    assert!(cx.debug_bounds("flow").is_some(), "the bar");
    assert!(cx.debug_bounds("flow-7").is_some(), "the slotted hint");
    assert!(cx.debug_bounds("flow-1").is_some(), "the hint by position");
    assert!(cx.debug_bounds("flow-0").is_none(), "no hint at 0");
}

#[gpui::test]
fn a_flowing_bar_wraps_whole_hints_onto_a_second_line(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        let items = (0..8)
            .map(|n| item(Modifiers::COMMAND, "C", &format!("A hint {n}")))
            .collect();
        div()
            .w(px(300.))
            .child(HintBar::flow("flow", items))
            .into_any_element()
    });
    let first = cx.debug_bounds("flow-0").expect("the first hint");
    let last_on_first_line = (0..8)
        .filter_map(|n| cx.debug_bounds(Box::leak(format!("flow-{n}").into_boxed_str())))
        .filter(|bounds| bounds.origin.y == first.origin.y)
        .count();
    assert!(last_on_first_line < 8, "the hints did not wrap");
}

// =========================================================
// One line, "… N more" and the list of the hidden hints
// =========================================================

#[test]
fn the_most_hints_that_fit_is_the_largest_count_the_check_accepts() {
    assert_eq!(most_that_fit(4, |_| true), 4);
    assert_eq!(most_that_fit(4, |shown| shown <= 2), 2);
    assert_eq!(most_that_fit(4, |shown| shown == 0), 0);
    assert_eq!(most_that_fit(0, |_| true), 0);
}

#[test]
fn no_count_fitting_leaves_none_of_the_other_hints() {
    assert_eq!(most_that_fit(3, |_| false), 0);
}

#[test]
fn the_check_runs_from_all_hints_downwards_and_stops_at_the_first_fit() {
    let asked = RefCell::new(Vec::new());
    most_that_fit(4, |shown| {
        asked.borrow_mut().push(shown);
        shown <= 2
    });
    assert_eq!(*asked.borrow(), [4, 3, 2]);
}

#[test]
fn the_more_hint_counts_the_hidden_hints() {
    assert_eq!(more_item(3).label, "3 more");
    assert_eq!(more_item(3).caps, vec![vec!["…".to_owned()]]);
    assert_eq!(more_label(1), "1 more hint");
    assert_eq!(more_label(3), "3 more hints");
}

#[test]
fn a_hint_action_compares_by_its_action_and_names_it_when_debugged() {
    assert_eq!(HintAction::new(Pick(1)), HintAction::new(Pick(1)));
    assert_ne!(HintAction::new(Pick(1)), HintAction::new(Pick(2)));
    assert_ne!(HintAction::new(Pick(1)), HintAction::new(Other));
    let action = HintAction::new(Pick(3));
    assert_eq!(action.clone(), action);
    assert!(format!("{action:?}").contains("Pick"), "{action:?}");
}

#[test]
fn a_hint_with_an_action_differs_from_one_without() {
    assert_ne!(open().runs(HintAction::new(Pick(0))), open());
    assert_eq!(
        open().runs(HintAction::new(Pick(0))),
        open().runs(HintAction::new(Pick(0)))
    );
    assert!(open().action.is_none());
}

/// A window with one bar of `width` points whose hints the tests change.
struct Host {
    width: f32,
    /// Space above the bar, so a list has room to open upwards.
    above: f32,
    primary: Option<HintItem>,
    others: Vec<HintItem>,
}

impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = HintBar::new("bar", self.primary.clone(), self.others.clone());
        crate::theme::window_root(cx)
            .flex()
            .flex_col()
            .child(div().h(px(self.above)))
            .child(div().w(px(self.width)).child(bar))
    }
}

/// Every hint runs `Pick` with its own position among the others.
fn picking(count: usize) -> Vec<HintItem> {
    (0..count)
        .map(|index| {
            item(Modifiers::COMMAND, "C", &format!("Hint number {index}"))
                .runs(HintAction::new(Pick(index)))
        })
        .collect()
}

fn host(
    cx: &mut TestAppContext,
    width: f32,
    primary: Option<HintItem>,
    others: Vec<HintItem>,
) -> (Entity<Host>, &mut VisualTestContext) {
    // The widths below are measured with the macOS caps.
    cx.update(|cx| cx.set_global(KeySystem(Mac)));
    let (view, cx) = cx.add_window_view(|_, _| Host {
        width,
        above: 300.0,
        primary,
        others,
    });
    cx.run_until_parked();
    (view, cx)
}

fn change(
    view: &Entity<Host>,
    cx: &mut VisualTestContext,
    change: impl FnOnce(&mut Host) + 'static,
) {
    view.update(cx, |host, cx| {
        change(host);
        cx.notify();
    });
    cx.run_until_parked();
}

/// A selector the test names at run time. The leak is a few bytes per
/// test.
fn selector(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn bounds_of(cx: &mut VisualTestContext, name: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector(name))
}

/// How many of the first `of` other hints the bar draws.
fn visible(cx: &mut VisualTestContext, of: usize) -> usize {
    (0..of)
        .filter(|index| bounds_of(cx, format!("bar-{index}")).is_some())
        .count()
}

/// How many rows the open list has.
fn rows(cx: &mut VisualTestContext, of: usize) -> usize {
    (0..of)
        .filter(|index| bounds_of(cx, format!("bar-hidden-{index}")).is_some())
        .count()
}

fn hover_more(cx: &mut VisualTestContext) {
    let more = cx.debug_bounds("bar-more").expect("the more hint is drawn");
    cx.simulate_mouse_move(more.center(), None, GpuiModifiers::default());
}

fn the_picks(cx: &mut VisualTestContext) -> Rc<RefCell<Vec<usize>>> {
    let picks = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&picks);
    cx.update(|_, cx| {
        cx.on_action(move |pick: &Pick, _| record.borrow_mut().push(pick.0));
    });
    picks
}

#[gpui::test]
fn hints_that_fit_leave_nothing_out_and_show_no_more_hint(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 680.0, Some(primary), others);
    assert_eq!(visible(cx, 4), 4);
    assert!(cx.debug_bounds("bar-more").is_none());
}

#[gpui::test]
fn the_bar_is_one_line_high_whatever_the_hints_and_the_width(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (view, cx) = host(cx, 680.0, Some(primary), others);
    for width in [680.0, 300.0, 120.0] {
        change(&view, cx, move |host| host.width = width);
        let bar = cx.debug_bounds("bar").expect("the bar is drawn");
        assert_eq!(f32::from(bar.size.height), HintBar::HEIGHT, "at {width}");
    }
}

#[gpui::test]
fn hints_that_do_not_fit_make_way_for_the_more_hint(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    let bar = cx.debug_bounds("bar").expect("the bar is drawn");
    let shown = visible(cx, 4);
    assert!(shown < 4, "{shown} of 4 hints on 300 points");
    let mut drawn = vec![
        cx.debug_bounds("bar-primary").expect("the primary hint"),
        cx.debug_bounds("bar-more").expect("the more hint"),
    ];
    for index in 0..shown {
        drawn.push(bounds_of(cx, format!("bar-{index}")).expect("a shown hint"));
    }
    for (index, hint) in drawn.iter().enumerate() {
        assert!(
            hint.left() >= bar.left() && hint.right() <= bar.right(),
            "{hint:?} leaves {bar:?}"
        );
        for other in &drawn[index + 1..] {
            assert!(!hint.intersects(other), "{hint:?} runs into {other:?}");
        }
    }
}

#[gpui::test]
fn the_hints_that_stay_are_the_first_ones_in_order(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 400.0, Some(primary), others);
    let shown = visible(cx, 4);
    assert!((1..4).contains(&shown), "{shown} of 4 hints on 400 points");
    for index in 0..4 {
        assert_eq!(
            bounds_of(cx, format!("bar-{index}")).is_some(),
            index < shown,
            "hint {index}"
        );
    }
}

#[gpui::test]
fn one_hint_too_many_hides_exactly_that_one(cx: &mut TestAppContext) {
    let (primary, _) = many();
    let (view, cx) = host(cx, 680.0, Some(primary), picking(4));
    // The bar narrows until the first hint goes. A step is smaller than
    // any hint, so one hint goes at a time.
    let mut width = 680.0;
    while cx.debug_bounds("bar-more").is_none() {
        width -= 5.0;
        assert!(width > 100.0, "no hint ever left");
        change(&view, cx, move |host| host.width = width);
    }
    assert_eq!(visible(cx, 4), 3);
    hover_more(cx);
    assert_eq!(rows(cx, 4), 1);
}

#[gpui::test]
fn a_hidden_hint_is_listed_in_a_row_that_runs_its_own_action(cx: &mut TestAppContext) {
    let (primary, _) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), picking(4));
    let picks = the_picks(cx);
    let shown = visible(cx, 4);
    hover_more(cx);
    assert_eq!(rows(cx, 4), 4 - shown, "the list holds the hidden hints");
    let first_row = cx.debug_bounds("bar-hidden-0").expect("the first row");
    cx.simulate_click(first_row.center(), GpuiModifiers::default());
    assert_eq!(*picks.borrow(), [shown], "the first hidden hint's action");
}

#[gpui::test]
fn a_primary_hint_wider_than_the_bar_is_cut_and_the_others_make_way(cx: &mut TestAppContext) {
    let long = "Open the selected document in the editor that was used last".repeat(3);
    let (_, cx) = host(
        cx,
        400.0,
        Some(item(Modifiers::NONE, "Enter", &long)),
        picking(3),
    );
    let bar = cx.debug_bounds("bar").expect("the bar is drawn");
    let primary = cx.debug_bounds("bar-primary").expect("the primary hint");
    let more = cx.debug_bounds("bar-more").expect("the more hint");
    assert_eq!(visible(cx, 3), 0);
    assert!(primary.right() <= bar.right(), "{primary:?} leaves {bar:?}");
    assert!(more.right() <= bar.right(), "{more:?} leaves {bar:?}");
    assert!(!primary.intersects(&more), "{primary:?} runs into {more:?}");
}

#[gpui::test]
fn a_primary_hint_alone_wider_than_the_bar_is_cut_without_a_more_hint(cx: &mut TestAppContext) {
    let long = "Open the selected document in the editor that was used last".repeat(3);
    let (_, cx) = host(
        cx,
        400.0,
        Some(item(Modifiers::NONE, "Enter", &long)),
        vec![],
    );
    let bar = cx.debug_bounds("bar").expect("the bar is drawn");
    let primary = cx.debug_bounds("bar-primary").expect("the primary hint");
    assert!(primary.right() <= bar.right(), "{primary:?} leaves {bar:?}");
    assert!(cx.debug_bounds("bar-more").is_none());
}

#[gpui::test]
fn a_bar_without_a_primary_hint_keeps_the_others_on_the_right(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 680.0, None, picking(2));
    let bar = cx.debug_bounds("bar").expect("the bar is drawn");
    let last = cx.debug_bounds("bar-1").expect("the last hint");
    assert!(cx.debug_bounds("bar-primary").is_none());
    assert_eq!(visible(cx, 2), 2);
    // The bar's right padding is 20 points.
    assert_eq!(f32::from(last.right()), f32::from(bar.right()) - 20.0);
}

#[gpui::test]
fn without_a_primary_hint_the_others_still_make_way_for_the_more_hint(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 200.0, None, picking(4));
    assert!(visible(cx, 4) < 4);
    assert!(cx.debug_bounds("bar-more").is_some());
}

#[gpui::test]
fn a_resize_changes_what_is_hidden_in_the_next_frame(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (view, cx) = host(cx, 680.0, Some(primary), others);
    assert_eq!(visible(cx, 4), 4);
    change(&view, cx, |host| host.width = 300.0);
    let narrow = visible(cx, 4);
    assert!(narrow < 4 && cx.debug_bounds("bar-more").is_some());
    change(&view, cx, |host| host.width = 500.0);
    let wider = visible(cx, 4);
    assert!(wider > narrow, "{wider} after widening, {narrow} before");
    change(&view, cx, |host| host.width = 680.0);
    assert_eq!(visible(cx, 4), 4);
    assert!(cx.debug_bounds("bar-more").is_none());
}

#[gpui::test]
fn other_hints_change_what_is_hidden_in_the_next_frame(cx: &mut TestAppContext) {
    let (view, cx) = host(cx, 300.0, Some(open()), picking(1));
    assert!(cx.debug_bounds("bar-more").is_none());
    change(&view, cx, |host| host.others = picking(6));
    assert!(cx.debug_bounds("bar-more").is_some());
    change(&view, cx, |host| host.others = picking(1));
    assert!(cx.debug_bounds("bar-more").is_none());
}

#[gpui::test]
fn the_list_opens_when_the_pointer_comes_onto_the_more_hint(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    assert!(cx.debug_bounds("popover-content").is_none());
    hover_more(cx);
    assert!(cx.debug_bounds("popover-content").is_some());
}

#[gpui::test]
fn a_click_on_the_more_hint_opens_the_list_too(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    let more = cx.debug_bounds("bar-more").expect("the more hint is drawn");
    cx.simulate_click(more.center(), GpuiModifiers::default());
    assert!(cx.debug_bounds("popover-content").is_some());
}

#[gpui::test]
fn the_list_closes_when_the_pointer_leaves_hint_and_list(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    hover_more(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    cx.simulate_mouse_move(list.center(), None, GpuiModifiers::default());
    assert!(cx.debug_bounds("popover-content").is_some(), "on the list");
    cx.simulate_mouse_move(point(px(900.), px(700.)), None, GpuiModifiers::default());
    assert!(cx.debug_bounds("popover-content").is_none());
}

#[gpui::test]
fn the_list_closes_on_a_click_outside(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    hover_more(cx);
    assert!(cx.debug_bounds("popover-content").is_some());
    cx.simulate_click(point(px(900.), px(700.)), GpuiModifiers::default());
    assert!(cx.debug_bounds("popover-content").is_none());
}

#[gpui::test]
fn a_click_on_a_row_closes_the_list_after_running_the_action(cx: &mut TestAppContext) {
    let (primary, _) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), picking(4));
    let picks = the_picks(cx);
    hover_more(cx);
    let row = cx.debug_bounds("bar-hidden-0").expect("a row");
    cx.simulate_click(row.center(), GpuiModifiers::default());
    assert_eq!(picks.borrow().len(), 1);
    assert!(cx.debug_bounds("popover-content").is_none());
}

#[gpui::test]
fn a_row_of_a_hint_without_an_action_does_nothing(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = host(cx, 300.0, Some(primary), others);
    let picks = the_picks(cx);
    hover_more(cx);
    let row = cx.debug_bounds("bar-hidden-0").expect("a row");
    cx.simulate_click(row.center(), GpuiModifiers::default());
    assert!(picks.borrow().is_empty());
    assert!(cx.debug_bounds("popover-content").is_some(), "stays open");
}

#[gpui::test]
fn the_list_follows_changing_hints_and_goes_when_nothing_is_hidden(cx: &mut TestAppContext) {
    let (primary, _) = many();
    let (view, cx) = host(cx, 300.0, Some(primary), picking(6));
    hover_more(cx);
    let before = rows(cx, 6);
    change(&view, cx, |host| host.others = picking(8));
    assert!(rows(cx, 8) > before, "the list lists the new hidden hint");
    change(&view, cx, |host| host.others = picking(1));
    assert!(cx.debug_bounds("popover-content").is_none());
    assert!(cx.debug_bounds("bar-more").is_none());
}

/// The window's bounds in its own coordinates.
fn window_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.update(|window, _| Bounds::new(point(px(0.), px(0.)), window.viewport_size()))
}

#[gpui::test]
fn a_list_taller_than_the_window_stays_inside_it_and_scrolls(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 300.0, Some(open()), picking(60));
    hover_more(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    let window = window_bounds(cx);
    assert!(
        list.top() >= window.top() && list.bottom() <= window.bottom(),
        "{list:?} leaves {window:?}"
    );
    let last = (0..60)
        .rev()
        .find_map(|index| bounds_of(cx, format!("bar-hidden-{index}")))
        .expect("a row");
    assert!(
        last.bottom() > list.bottom(),
        "the rows do not scroll in the list"
    );
}

#[gpui::test]
fn the_list_of_a_bar_in_the_left_half_of_the_window_starts_at_the_hint(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 300.0, Some(open()), picking(4));
    hover_more(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    let more = cx.debug_bounds("bar-more").expect("the more hint");
    assert!(more.center().x < window_bounds(cx).center().x);
    assert_eq!(list.left(), more.left());
}

#[gpui::test]
fn the_list_of_a_bar_in_the_right_half_of_the_window_ends_at_the_hint(cx: &mut TestAppContext) {
    let (view, cx) = host(cx, 300.0, Some(open()), picking(20));
    let width = f32::from(window_bounds(cx).size.width);
    change(&view, cx, move |host| host.width = width);
    hover_more(cx);
    let list = cx
        .debug_bounds("popover-content")
        .expect("the list is open");
    let more = cx.debug_bounds("bar-more").expect("the more hint");
    assert!(more.center().x > window_bounds(cx).center().x);
    assert_eq!(list.right(), more.right());
}

#[test]
fn a_row_of_the_list_and_the_hint_read_the_same_to_assistive_technology() {
    let hint = item(Modifiers::COMMAND, "C", "Copy");
    assert_eq!(hint.spoken(Mac), "Command C, Copy");
}
