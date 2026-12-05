// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{
    Count, bounds_around_focus, click, focus_first_tab_stop, press, ring_pixels, target,
};
use crate::test_support::{laid_out_height, probe};

fn recording(checked: bool, asked: &Rc<RefCell<Vec<bool>>>) -> Checkbox {
    let asked = asked.clone();
    Checkbox::new("level", checked, "Warnings")
        .on_change(move |value, _, _| asked.borrow_mut().push(*value))
}

#[gpui::test]
fn the_row_is_as_high_as_its_label_line(cx: &mut TestAppContext) {
    for checked in [false, true] {
        let height = laid_out_height(cx, move || {
            Checkbox::new("c", checked, "Warnings").into_any_element()
        });
        assert_eq!(height, Checkbox::HEIGHT);
    }
}

#[gpui::test]
fn a_click_on_the_row_asks_for_the_opposite_value(cx: &mut TestAppContext) {
    for shown in [false, true] {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(shown, &asked))
        });
        click(cx);
        assert_eq!(*asked.borrow(), [!shown]);
    }
}

#[gpui::test]
fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = probe(cx, {
        let asked = asked.clone();
        move || target(recording(false, &asked))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(*asked.borrow(), [true, true]);
}

#[gpui::test]
fn a_disabled_checkbox_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            target(
                Checkbox::new("c", false, "Warnings")
                    .disabled(true)
                    .on_change(move |_, _, _| count.bump()),
            )
        }
    });
    click(cx);
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || {
            Checkbox::new("c", false, "Warnings")
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
fn the_checkbox_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || Checkbox::new("c", false, "Warnings").into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn the_focus_ring_leaves_the_row_and_its_box_where_and_as_big_as_they_were(
    cx: &mut TestAppContext,
) {
    let (_, cx) = probe(cx, || target(Checkbox::new("c", false, "Warnings")));
    let (before, after) = bounds_around_focus(cx, &["target", "checkbox-box"]);
    assert_eq!(before, after);
}

#[test]
fn the_checkbox_has_the_checkbox_role_and_is_named_by_its_text() {
    assert_eq!(
        Checkbox::new("c", true, "Warnings").accessible(),
        &Accessible::labelled(Role::CheckBox, "Warnings")
    );
}
