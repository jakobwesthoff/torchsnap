// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::keys::Modifiers;
use crate::test_support::{laid_out_height, probe};

fn item(modifiers: Modifiers, key: &str, label: &str) -> HintItem {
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

/// Hints that together are wider than the bar: the label of a hint
/// must not run into the key caps of the next one.
#[gpui::test]
fn hints_wider_than_the_bar_do_not_overlap(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (_, cx) = probe(cx, bar_in_420(primary, others));
    let bar = cx.debug_bounds("bar").expect("the bar is drawn");
    let mut hints = vec![cx.debug_bounds("bar-primary").expect("primary hint")];
    for selector in ["bar-0", "bar-1", "bar-2", "bar-3"] {
        hints.push(cx.debug_bounds(selector).expect("a secondary hint"));
    }
    for (index, hint) in hints.iter().enumerate() {
        for other in &hints[index + 1..] {
            assert!(!hint.intersects(other), "{hint:?} runs into {other:?}");
        }
        assert!(hint.right() <= bar.right(), "{hint:?} leaves {bar:?}");
    }
}

/// Every label stays whole and the bar grows by a line when the hints
/// do not fit.
#[gpui::test]
fn hints_wider_than_the_bar_grow_it_by_a_line(cx: &mut TestAppContext) {
    let (primary, mut others) = many();
    others.pop();
    let (bar, _) = probe(cx, bar_in_420(primary, others));
    let height = f32::from(bar.size.height);
    assert!(
        height > HintBar::HEIGHT && height <= HintBar::MAX_HEIGHT,
        "{height} is not between one and two lines"
    );
}

/// A bar narrow enough for three lines holds every hint whole: none is
/// cut off at the bottom.
#[gpui::test]
fn hints_on_a_third_line_stay_inside_the_bar(cx: &mut TestAppContext) {
    let (primary, others) = many();
    let (bar, cx) = probe(cx, move || {
        div()
            .w(px(200.))
            .child(HintBar::new("bar", Some(primary.clone()), others.clone()))
            .into_any_element()
    });
    let height = f32::from(bar.size.height);
    assert!(
        height > HintBar::MAX_HEIGHT,
        "{height} is not more than two lines"
    );
    for selector in ["bar-primary", "bar-0", "bar-1", "bar-2", "bar-3"] {
        let hint = cx.debug_bounds(selector).expect("a hint is drawn");
        assert!(hint.bottom() <= bar.bottom(), "{hint:?} leaves {bar:?}");
    }
}

#[gpui::test]
fn a_label_of_any_length_stays_within_the_tallest_bar(cx: &mut TestAppContext) {
    let long = "Open the selected document in the editor that was used last".repeat(3);
    let height = laid_out_height(
        cx,
        bar_in_420(
            item(Modifiers::NONE, "Enter", &long),
            vec![item(Modifiers::COMMAND, "C", &long)],
        ),
    );
    assert!(height <= HintBar::MAX_HEIGHT, "{height}");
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
        open().accessible(),
        Accessible::labelled(Role::Group, "Return, Open")
    );
    assert_eq!(
        item(Modifiers::COMMAND, "C", "Copy").accessible(),
        Accessible::labelled(Role::Group, "Command C, Copy")
    );
}

#[test]
fn the_hints_bar_is_a_status_that_lists_every_hint() {
    let items = [open(), item(Modifiers::COMMAND, "C", "Copy")];
    assert_eq!(
        hints_accessible(items.iter()),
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
    open().also(Combo::new(Modifiers::NONE, "Escape"))
}

#[test]
fn a_hint_with_two_combinations_names_both() {
    assert_eq!(
        two_keys().accessible(),
        Accessible::labelled(Role::Group, "Return and Escape, Open")
    );
    assert_eq!(two_keys().combos.len(), 2);
    assert_eq!(
        HintItem::keys(Vec::new(), "Nothing").accessible(),
        Accessible::labelled(Role::Group, ", Nothing")
    );
}

#[test]
fn the_status_of_a_bar_lists_every_hint_in_order() {
    let items = [open(), item(Modifiers::COMMAND, "C", "Copy")];
    assert_eq!(
        hints_accessible(&items),
        Accessible::labelled(Role::Status, "Return, Open. Command C, Copy")
    );
    assert_eq!(
        hints_accessible(&[]),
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
