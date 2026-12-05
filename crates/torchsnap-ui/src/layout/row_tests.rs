// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, InteractiveElement, Modifiers, Pixels, Point, StatefulInteractiveElement, Styled,
    TestAppContext, div, point, px,
};

use super::*;
use crate::layout::section::Section;
use crate::test_support::{laid_out_height, probe};

/// The height `row` takes as the only child of a section, without the
/// card's border.
fn height_in_section(cx: &mut TestAppContext, row: impl Fn() -> Row + 'static) -> f32 {
    laid_out_height(cx, move || {
        Section::new("s").child(row()).into_any_element()
    }) - 2.0 * Section::BORDER
}

#[test]
fn the_label_group_is_named_by_the_label_and_the_description() {
    let label: SharedString = "Launch at login".into();
    let description: SharedString = "Starts Torchsnap with the Mac".into();
    assert_eq!(
        text_accessible(&label, None, false),
        Accessible::labelled(Role::Group, "Launch at login")
    );
    assert_eq!(
        text_accessible(&label, Some(&description), false),
        Accessible::labelled(
            Role::Group,
            "Launch at login, Starts Torchsnap with the Mac"
        )
    );
}

#[test]
fn a_disabled_row_flags_its_label_group_disabled() {
    let label: SharedString = "Launch at login".into();
    assert!(!text_accessible(&label, None, false).disabled);
    assert!(text_accessible(&label, None, true).disabled);
    assert!(Row::new("row", "Launch at login").disabled(true).disabled);
}

fn control_stub() -> gpui::AnyElement {
    div().w(px(40.)).h(px(24.)).into_any_element()
}

fn at(bounds: Bounds<Pixels>, dx: f32, dy: f32) -> Point<Pixels> {
    point(bounds.origin.x + px(dx), bounds.origin.y + px(dy))
}

#[gpui::test]
fn a_row_of_one_line_texts_has_its_base_height(cx: &mut TestAppContext) {
    let plain = height_in_section(cx, || {
        Row::new("r", "Launch at login").control(control_stub())
    });
    assert_eq!(plain, Row::HEIGHT);
    let described = height_in_section(cx, || {
        Row::new("r", "Launch at login")
            .description("Starts Torchsnap when you log in")
            .control(control_stub())
    });
    assert_eq!(described, Row::HEIGHT_WITH_DESCRIPTION);
}

#[gpui::test]
fn a_row_alone_has_no_spacing(cx: &mut TestAppContext) {
    let (row, cx) = probe(cx, || {
        Row::new("r", "Launch at login")
            .control(
                div()
                    .debug_selector(|| "row-control".into())
                    .w(px(40.))
                    .h(px(24.)),
            )
            .into_any_element()
    });
    let control = cx
        .debug_bounds("row-control")
        .expect("the control is marked");
    assert_eq!(
        f32::from(row.size.height),
        Row::HEIGHT - 2.0 * Section::INSET_Y
    );
    assert_eq!(control.right(), row.right());
}

const WRAPPING_DESCRIPTION: &str = "Once a day, Torchsnap asks torchsnap.app for the newest \
        version. The request carries your IP address and nothing else about you.";

#[gpui::test]
fn a_description_that_wraps_grows_the_row_and_stays_inside_it(cx: &mut TestAppContext) {
    let (card, cx) = probe(cx, || {
        div()
            .w(px(300.))
            .child(
                Section::new("s").child(
                    Row::new("r", "Check for updates automatically")
                        .description(WRAPPING_DESCRIPTION)
                        .control(
                            div()
                                .debug_selector(|| "row-control".into())
                                .w(px(40.))
                                .h(px(20.)),
                        ),
                ),
            )
            .into_any_element()
    });
    let control = cx
        .debug_bounds("row-control")
        .expect("debug builds record the control's bounds");
    let description = cx
        .debug_bounds("row-description")
        .expect("debug builds record the description's bounds");
    let row = Bounds::from_corners(
        point(card.left(), card.top() + px(Section::BORDER)),
        point(card.right(), card.bottom() - px(Section::BORDER)),
    );
    assert!(
        row.size.height > px(Row::HEIGHT_WITH_DESCRIPTION),
        "the row is {:?} high, no more than a one-line description needs",
        row.size.height
    );
    assert!(
        description.size.height > px(16.),
        "the description does not wrap at this width"
    );
    assert!(
        description.bottom() <= row.bottom() - px(10.),
        "the description ends at {:?}, the row at {:?}",
        description.bottom(),
        row.bottom()
    );
    assert_eq!(
        control.center().y,
        row.center().y,
        "the control is not centred in the grown row"
    );
}

#[gpui::test]
fn a_control_taller_than_the_text_sets_the_row_height_and_stays_centred(cx: &mut TestAppContext) {
    let height = height_in_section(cx, || {
        Row::new("r", "Launch at login").control(div().w(px(40.)).h(px(80.)))
    });
    assert_eq!(height, 80. + 20.);
}

#[gpui::test]
fn a_label_click_runs_the_handler_and_a_control_click_does_not(cx: &mut TestAppContext) {
    let toggled = Rc::new(Cell::new(0));
    let control_clicked = Rc::new(Cell::new(0));
    let (bounds, cx) = probe(cx, {
        let toggled = toggled.clone();
        let control_clicked = control_clicked.clone();
        move || {
            let toggled = toggled.clone();
            let control_clicked = control_clicked.clone();
            Row::new("r", "Launch at login")
                .control(
                    div()
                        .id("control")
                        .w(px(40.))
                        .h(px(20.))
                        .on_click(move |_, _, _| control_clicked.set(control_clicked.get() + 1)),
                )
                .on_label_click(move |_, _| toggled.set(toggled.get() + 1))
                .into_any_element()
        }
    });

    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
    assert_eq!((toggled.get(), control_clicked.get()), (1, 0));

    let right_edge = f32::from(bounds.size.width) - 36.;
    cx.simulate_click(at(bounds, right_edge, 12.), Modifiers::none());
    assert_eq!((toggled.get(), control_clicked.get()), (1, 1));
}

#[gpui::test]
fn a_disabled_row_ignores_label_clicks(cx: &mut TestAppContext) {
    let toggled = Rc::new(Cell::new(0));
    let (bounds, cx) = probe(cx, {
        let toggled = toggled.clone();
        move || {
            let toggled = toggled.clone();
            Row::new("r", "Launch at login")
                .on_label_click(move |_, _| toggled.set(toggled.get() + 1))
                .disabled(true)
                .into_any_element()
        }
    });
    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
    assert_eq!(toggled.get(), 0);
}

#[gpui::test]
fn a_row_without_a_handler_survives_a_click(cx: &mut TestAppContext) {
    let (bounds, cx) = probe(cx, || Row::new("r", "Name").into_any_element());
    cx.simulate_click(at(bounds, 24., 12.), Modifiers::none());
}
