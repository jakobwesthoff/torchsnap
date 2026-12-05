// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{ElementId, IntoElement, TestAppContext};

use super::*;
use crate::test_support::{laid_out_height, probe};

#[gpui::test]
fn a_stat_row_of_one_line_has_its_base_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        StatRow::new("stat", "Gadgets", "12").into_any_element()
    });
    assert_eq!(height, StatRow::HEIGHT);
}

#[gpui::test]
fn a_label_that_wraps_grows_the_row_and_stays_inside_it(cx: &mut TestAppContext) {
    let (row, cx) = probe(cx, || {
        div()
            .w(px(200.))
            .child(StatRow::new(
                "stat",
                "Gadgets that failed to load at start-up",
                "12",
            ))
            .into_any_element()
    });
    let label = cx
        .debug_bounds("stat-row-label")
        .expect("debug builds record the label's bounds");
    assert!(
        row.size.height > px(StatRow::HEIGHT),
        "the row is {:?} high and the label wraps",
        row.size.height
    );
    assert!(
        label.bottom() <= row.bottom() - px(8.),
        "the label ends at {:?}, the row at {:?}",
        label.bottom(),
        row.bottom()
    );
}

#[gpui::test]
fn the_label_sits_left_and_the_value_right(cx: &mut TestAppContext) {
    let (row, cx) = probe(cx, || {
        StatRow::new("stat", "Gadgets", "12").into_any_element()
    });
    let label = cx
        .debug_bounds("stat-row-label")
        .expect("the label is drawn");
    let value = cx
        .debug_bounds("stat-row-value")
        .expect("the value is drawn");
    assert_eq!(label.left() - row.left(), gpui::px(StatRow::PADDING_X));
    assert_eq!(row.right() - value.right(), gpui::px(StatRow::PADDING_X));
}

#[test]
fn label_and_value_are_text_nodes_below_the_rows_id() {
    let row = StatRow::new("stat-memory", "Memory", "182.4 MB");
    let (label, value) = row.texts();
    let owner = ElementId::from("stat-memory");
    assert_eq!(label.id(), Some(&ElementId::from((owner.clone(), "label"))));
    assert_eq!(label.text().as_ref(), "Memory");
    assert_eq!(value.id(), Some(&ElementId::from((owner, "value"))));
    assert_eq!(value.text().as_ref(), "182.4 MB");
}

#[test]
fn rows_with_different_ids_get_different_text_ids() {
    let (a, _) = StatRow::new("stat-a", "Same", "1").texts();
    let (b, _) = StatRow::new("stat-b", "Same", "1").texts();
    assert_ne!(a.id(), b.id());
}

#[test]
fn values_use_tabular_figures() {
    assert_eq!(
        tabular_figures().tag_value_list(),
        [("tnum".to_string(), 1)]
    );
}
