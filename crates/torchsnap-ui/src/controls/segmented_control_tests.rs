// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{Count, click_selector, focus_tab_stop, press, ring_pixels, target};
use crate::test_support::{laid_out_height, probe};

fn options() -> Vec<SegmentOption> {
    vec![
        SegmentOption::new("list", "List"),
        SegmentOption::new("tree", "Tree"),
        SegmentOption::new("raw", "Raw"),
    ]
}

fn recording(selected: &str, chosen: &Rc<RefCell<Vec<String>>>) -> SegmentedControl {
    let chosen = chosen.clone();
    SegmentedControl::new("view", "View", options(), selected.to_string())
        .on_change(move |value, _, _| chosen.borrow_mut().push(value.to_string()))
}

#[gpui::test]
fn the_track_takes_its_fixed_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        SegmentedControl::new("v", "View", options(), "list").into_any_element()
    });
    assert_eq!(height, SegmentedControl::HEIGHT);
}

#[gpui::test]
fn a_click_on_another_segment_reports_its_value(cx: &mut TestAppContext) {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let chosen = chosen.clone();
        move || target(recording("list", &chosen))
    });
    click_selector(cx, "segment-2");
    click_selector(cx, "segment-1");
    assert_eq!(*chosen.borrow(), ["raw", "tree"]);
}

#[gpui::test]
fn a_click_on_the_shown_segment_reports_nothing(cx: &mut TestAppContext) {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let chosen = chosen.clone();
        move || target(recording("tree", &chosen))
    });
    click_selector(cx, "segment-1");
    assert!(chosen.borrow().is_empty());
}

/// A control that keeps the chosen value the way a window does: the
/// handler stores it and asks for a new frame.
fn keeping(current: &Rc<RefCell<String>>, log: &Rc<RefCell<Vec<String>>>) -> SegmentedControl {
    let (current, log) = (current.clone(), log.clone());
    let selected = current.borrow().clone();
    SegmentedControl::new("view", "View", options(), selected).on_change(move |value, window, _| {
        *current.borrow_mut() = value.to_string();
        log.borrow_mut().push(value.to_string());
        window.refresh();
    })
}

fn kept<'a>(
    cx: &'a mut TestAppContext,
    start: &str,
) -> (Rc<RefCell<Vec<String>>>, &'a mut gpui::VisualTestContext) {
    let current = Rc::new(RefCell::new(start.to_string()));
    let log = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let log = log.clone();
        move || target(keeping(&current, &log))
    });
    (log, cx)
}

#[gpui::test]
fn only_the_chosen_segment_is_a_tab_stop(cx: &mut TestAppContext) {
    let (log, cx) = kept(cx, "raw");
    focus_tab_stop(cx, 1);
    // A second Tab stays on the chosen segment, which is the only
    // stop, so Enter on it has nothing new to report. With every
    // segment a stop it would land on the first one and choose it.
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    assert_eq!(*log.borrow(), Vec::<String>::new());
}

#[gpui::test]
fn right_and_left_choose_the_neighbour_and_wrap(cx: &mut TestAppContext) {
    let (log, cx) = kept(cx, "list");
    focus_tab_stop(cx, 1);
    for key in ["right", "right", "right", "left"] {
        press(cx, key);
    }
    assert_eq!(*log.borrow(), ["tree", "raw", "list", "raw"]);
}

#[gpui::test]
fn down_and_up_work_like_right_and_left(cx: &mut TestAppContext) {
    let (log, cx) = kept(cx, "tree");
    focus_tab_stop(cx, 1);
    for key in ["down", "up", "up"] {
        press(cx, key);
    }
    assert_eq!(*log.borrow(), ["raw", "tree", "list"]);
}

#[gpui::test]
fn home_and_end_choose_the_first_and_last_segment(cx: &mut TestAppContext) {
    let (log, cx) = kept(cx, "tree");
    focus_tab_stop(cx, 1);
    press(cx, "end");
    press(cx, "home");
    assert_eq!(*log.borrow(), ["raw", "list"]);
}

#[gpui::test]
fn an_arrow_with_a_modifier_is_left_alone(cx: &mut TestAppContext) {
    let (log, cx) = kept(cx, "tree");
    focus_tab_stop(cx, 1);
    press(cx, "cmd-right");
    press(cx, "alt-left");
    assert!(log.borrow().is_empty());
}

#[gpui::test]
fn focus_follows_an_arrow_even_when_the_caller_keeps_the_old_value(cx: &mut TestAppContext) {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let chosen = chosen.clone();
        move || target(recording("tree", &chosen))
    });
    focus_tab_stop(cx, 1);
    press(cx, "right");
    // The shown segment is still "tree", so Enter on the focused "raw"
    // chooses it again.
    press(cx, "enter");
    assert_eq!(*chosen.borrow(), ["raw", "raw"]);
    press(cx, "space");
    assert_eq!(*chosen.borrow(), ["raw", "raw", "raw"]);
}

#[gpui::test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn a_disabled_control_reports_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            target(
                SegmentedControl::new("v", "View", options(), "list")
                    .disabled(true)
                    .on_change(move |_, _, _| count.bump()),
            )
        }
    });
    click_selector(cx, "segment-1");
    focus_tab_stop(cx, 2);
    for key in ["enter", "space", "right", "end"] {
        press(cx, key);
    }
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || {
            SegmentedControl::new("v", "View", options(), "list")
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn a_focused_segment_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || SegmentedControl::new("v", "View", options(), "list").into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[test]
fn a_segment_with_an_accessible_label_is_named_by_it() {
    let option =
        SegmentOption::new("clear", "Clear").aria_label("Clear the search field, then close");
    let segment = segment_accessible(&option, false, false);
    assert_eq!(
        segment.label.as_deref(),
        Some("Clear the search field, then close")
    );
}

#[test]
fn a_segment_is_a_radio_button_named_by_its_label() {
    let segment = segment_accessible(&SegmentOption::new("list", "List"), false, false);
    assert_eq!(segment.role, Role::RadioButton);
    assert_eq!(segment.label.as_deref(), Some("List"));
}

/// macOS reads the state of a radio button from its toggled state;
/// `selected` is only read for a tab.
#[test]
fn the_chosen_segment_is_toggled_on_and_the_others_off() {
    let chosen = segment_accessible(&SegmentOption::new("list", "List"), true, false);
    let other = segment_accessible(&SegmentOption::new("tree", "Tree"), false, false);
    assert_eq!(chosen.toggled, Some(true));
    assert_eq!(other.toggled, Some(false));
    assert_eq!(chosen.selected, None);
    assert_eq!(other.selected, None);
}

#[test]
fn a_disabled_control_disables_each_of_its_segments() {
    assert!(segment_accessible(&SegmentOption::new("list", "List"), true, true).disabled);
    assert!(!segment_accessible(&SegmentOption::new("list", "List"), true, false).disabled);
}

#[test]
fn the_group_has_the_radio_group_role_and_its_label() {
    let control = SegmentedControl::new("v", "View", options(), "list");
    assert_eq!(
        control.accessible(),
        &Accessible::labelled(Role::RadioGroup, "View")
    );
}
