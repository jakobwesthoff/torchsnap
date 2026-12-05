// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Facts as rows, laid out: the values of every fact start at one x
//! position, whatever the width of their labels, and a value too long for
//! the room it has is cut inside its column.

use torchsnap_ui_kit::components::{Fact, FactValue, FactsLayout, facts};

use torchsnap_ui_kit::tokens::Align;

use super::*;

fn fact(label: &str, value: &str) -> Fact {
    Fact {
        label: line(label),
        value: FactValue::Text(line(value)),
    }
}

/// Facts as rows inside a `div` keyed `box`, 300 points wide, with the
/// cell of each value keyed `value-<index>` so that its place can be read.
fn rows_in_a_box(facts_to_show: Vec<Fact>) -> Primitive<String> {
    let mut rows: Primitive<String> = facts(facts_to_show, FactsLayout::Rows, TextSize::Base);
    let Primitive::Div(columns) = &mut rows else {
        panic!("facts are a div");
    };
    let Primitive::Div(values) = &mut columns.children[1] else {
        panic!("the values are a div");
    };
    for (index, cell) in values.children.iter_mut().enumerate() {
        let Primitive::Div(cell) = cell else {
            panic!("a value cell is a div");
        };
        cell.key = Some(format!("value-{index}"));
    }
    // A view is a column, which stretches the facts to its width.
    Primitive::from(DivProps {
        key: Some("box".into()),
        layout: Layout {
            axis: Axis::Vertical,
            align: Align::Stretch,
            ..Layout::default()
        },
        sizing: width(300.0),
        children: vec![rows],
        ..DivProps::default()
    })
}

fn bounds_of(cx: &mut VisualTestContext, key: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(key).expect("the keyed div was laid out")
}

#[gpui::test]
fn the_values_of_facts_as_rows_start_at_one_x_position(cx: &mut TestAppContext) {
    let tree = rows_in_a_box(vec![
        fact("Tomorrow", "Sunny"),
        fact("Fri", "Light rain"),
        fact("Saturday", "Cloudy"),
    ]);
    let cx = draw(cx, Rc::default(), tree);
    let first = bounds_of(cx, "value-0");
    let second = bounds_of(cx, "value-1");
    let third = bounds_of(cx, "value-2");
    assert_eq!(first.origin.x, second.origin.x);
    assert_eq!(first.origin.x, third.origin.x);
    let container = bounds_of(cx, "box");
    assert!(
        first.origin.x > container.origin.x,
        "the labels take the room left of the values"
    );
    assert_eq!(
        second.origin.y - first.origin.y,
        px(20.0),
        "a fact is one row high"
    );
}

#[gpui::test]
fn a_value_too_long_for_its_column_is_cut_inside_the_column(cx: &mut TestAppContext) {
    let tree = rows_in_a_box(vec![
        fact(
            "Tomorrow",
            &"Sunny with a light breeze from the west ".repeat(4),
        ),
        fact("Fri", "Rain"),
    ]);
    let cx = draw(cx, Rc::default(), tree);
    let container = bounds_of(cx, "box");
    let long = bounds_of(cx, "value-0");
    assert_eq!(
        long.origin.x + long.size.width,
        container.origin.x + container.size.width,
        "the value column takes the rest of the width and no more"
    );
}
