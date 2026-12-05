// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Bounds, Modifiers, ParentElement as _, Pixels, Point, TestAppContext, point, px};

use super::*;
use crate::layout::section::Section;
use crate::test_support::{laid_out_height, probe};

fn at(bounds: Bounds<Pixels>, dx: f32, dy: f32) -> Point<Pixels> {
    point(bounds.origin.x + px(dx), bounds.origin.y + px(dy))
}

/// The values the row asked for, in order.
type Asked = Rc<RefCell<Vec<bool>>>;

fn row(checked: bool, disabled: bool, asked: &Asked) -> gpui::AnyElement {
    let asked = asked.clone();
    SwitchRow::new("r-row", "r-switch", "Launch at login", checked)
        .selector("the-switch")
        .disabled(disabled)
        .on_change(move |wanted, _, _| asked.borrow_mut().push(wanted))
        .into_any_element()
}

#[gpui::test]
fn a_click_on_the_switch_asks_for_the_opposite_value(cx: &mut TestAppContext) {
    let asked = Asked::default();
    let (_, cx) = probe(cx, {
        let asked = asked.clone();
        move || row(false, false, &asked)
    });
    let switch = cx
        .debug_bounds("the-switch")
        .expect("the switch is wrapped");
    cx.simulate_click(switch.center(), Modifiers::none());
    assert_eq!(*asked.borrow(), [true]);
}

#[gpui::test]
fn a_click_on_the_label_asks_for_the_opposite_value(cx: &mut TestAppContext) {
    let asked = Asked::default();
    let (bounds, cx) = probe(cx, {
        let asked = asked.clone();
        move || row(true, false, &asked)
    });
    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
    assert_eq!(*asked.borrow(), [false]);
}

#[gpui::test]
fn a_disabled_row_asks_for_nothing(cx: &mut TestAppContext) {
    let asked = Asked::default();
    let (bounds, cx) = probe(cx, {
        let asked = asked.clone();
        move || row(false, true, &asked)
    });
    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
    let switch = cx
        .debug_bounds("the-switch")
        .expect("the switch is wrapped");
    cx.simulate_click(switch.center(), Modifiers::none());
    assert!(asked.borrow().is_empty());
}

#[gpui::test]
fn a_row_without_a_handler_survives_clicks(cx: &mut TestAppContext) {
    let (bounds, cx) = probe(cx, || {
        SwitchRow::new("r-row", "r-switch", "Name", true).into_any_element()
    });
    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
}

#[gpui::test]
fn the_row_is_a_row_in_height_with_and_without_a_description(cx: &mut TestAppContext) {
    let plain = laid_out_height(cx, || {
        Section::new("s")
            .child(SwitchRow::new("r-row", "r-switch", "Name", true))
            .into_any_element()
    });
    assert_eq!(plain, Row::HEIGHT + 2.0 * Section::BORDER);
    let described = laid_out_height(cx, || {
        Section::new("s")
            .child(SwitchRow::new("r-row", "r-switch", "Name", true).description("What it does"))
            .into_any_element()
    });
    assert_eq!(
        described,
        Row::HEIGHT_WITH_DESCRIPTION + 2.0 * Section::BORDER
    );
}

#[gpui::test]
fn the_selector_is_optional(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || {
        SwitchRow::new("r-row", "r-switch", "Name", true).into_any_element()
    });
    assert!(cx.debug_bounds("the-switch").is_none());
}
