// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The corners a rounded `div` hands to its first and last child, seen in
//! the quads of a drawn frame. The rule itself is tested without a window
//! in `corners_tests.rs`.

use torchsnap_ui_kit::components::{ListEntry, group, list_entry};
use torchsnap_ui_kit::tokens::Radius;
use torchsnap_ui_kit::{Edges, Space};

use super::*;

/// The corner radii in points, clockwise from the top left.
type Radii = [f32; 4];

/// The radii of the first painted quad that `matches`, in points.
fn quad_radii(
    cx: &mut VisualTestContext,
    matches: impl Fn(&gpui::Quad, &Theme) -> bool,
) -> Option<Radii> {
    cx.update(|window, cx| {
        let theme = Theme::of(cx);
        let scale = window.scale_factor();
        crate::test_support::quads::painted_quads(window)
            .into_iter()
            .find(|quad| matches(quad, &theme))
            .map(|quad| {
                let radii = quad.corner_radii;
                [
                    radii.top_left.0 / scale,
                    radii.top_right.0 / scale,
                    radii.bottom_right.0 / scale,
                    radii.bottom_left.0 / scale,
                ]
            })
    })
}

/// The corners of the selection fill.
fn fill_corners(cx: &mut VisualTestContext) -> Option<Radii> {
    quad_radii(cx, |quad, theme| {
        quad.background.as_solid() == Some(style::colour(Color::Selection, theme))
    })
}

/// The corners of the accent bar, the selected row's left border.
fn bar_corners(cx: &mut VisualTestContext) -> Option<Radii> {
    quad_radii(cx, |quad, theme| {
        quad.border_color == style::colour(Color::Accent(Step::of(9)), theme)
            && crate::test_support::quads::paints_border(quad)
    })
}

/// A group of rows keyed `row-1`, `row-2`, ...
fn group_of(rows: usize) -> Primitive<String> {
    group(
        None,
        (1..=rows)
            .map(|row| list_entry(ListEntry::new(format!("row-{row}"), line("A row"))))
            .collect(),
    )
}

fn selected(rows: &[&str]) -> Rc<TestHost> {
    Rc::new(TestHost {
        selected: rows.iter().map(|row| (*row).to_owned()).collect(),
        ..TestHost::default()
    })
}

/// The group's border is 1 point inside a 8 point corner, so the row's
/// curve starts 7 points in.
const INNER: f32 = 7.0;

#[gpui::test]
fn a_selected_last_row_of_a_group_follows_its_bottom_corners(cx: &mut TestAppContext) {
    let cx = draw(cx, selected(&["row-2"]), group_of(2));
    let expected = [0.0, 0.0, INNER, INNER];
    assert_eq!(fill_corners(cx), Some(expected), "the selection fill");
    assert_eq!(bar_corners(cx), Some(expected), "the accent bar");
}

#[gpui::test]
fn a_selected_first_row_of_a_group_follows_its_top_corners(cx: &mut TestAppContext) {
    let cx = draw(cx, selected(&["row-1"]), group_of(2));
    let expected = [INNER, INNER, 0.0, 0.0];
    assert_eq!(fill_corners(cx), Some(expected), "the selection fill");
    assert_eq!(bar_corners(cx), Some(expected), "the accent bar");
}

#[gpui::test]
fn the_only_row_of_a_group_follows_all_four_corners(cx: &mut TestAppContext) {
    let cx = draw(cx, selected(&["row-1"]), group_of(1));
    assert_eq!(fill_corners(cx), Some([INNER; 4]));
    assert_eq!(bar_corners(cx), Some([INNER; 4]));
}

#[gpui::test]
fn a_selected_row_between_two_others_stays_square(cx: &mut TestAppContext) {
    let cx = draw(cx, selected(&["row-2"]), group_of(3));
    assert_eq!(fill_corners(cx), Some([0.0; 4]));
    assert_eq!(bar_corners(cx), Some([0.0; 4]));
}

/// A tree drawn by [`TreeElement::in_corners`] with `corners`.
fn draw_in_corners(
    cx: &mut TestAppContext,
    corners: gpui::Corners<Pixels>,
    tree: Primitive<String>,
) -> &mut VisualTestContext {
    let (_, cx) = probe(cx, move || {
        let owner = selected(&["row-1"]) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree.clone()), owner)
            .in_corners(corners)
            .into_any_element()
    });
    cx
}

#[gpui::test]
fn a_tree_in_the_bottom_corners_of_a_host_box_rounds_its_fill_and_bar(cx: &mut TestAppContext) {
    let corners = gpui::Corners {
        top_left: px(0.0),
        top_right: px(0.0),
        bottom_right: px(16.0),
        bottom_left: px(16.0),
    };
    let cx = draw_in_corners(
        cx,
        corners,
        list_entry(ListEntry::new("row-1", line("A row"))),
    );
    let expected = [0.0, 0.0, 16.0, 16.0];
    assert_eq!(fill_corners(cx), Some(expected), "the selection fill");
    assert_eq!(bar_corners(cx), Some(expected), "the accent bar");
}

#[gpui::test]
fn a_tree_drawn_without_corners_stays_square(cx: &mut TestAppContext) {
    let cx = draw_in_corners(
        cx,
        gpui::Corners::default(),
        list_entry(ListEntry::new("row-1", line("A row"))),
    );
    assert_eq!(fill_corners(cx), Some([0.0; 4]));
    assert_eq!(bar_corners(cx), Some([0.0; 4]));
}

/// A column holding `children` in a `div` of radius `radius` with a 1
/// point border, with `overflow` and `padding`.
fn rounded_box(
    radius: Radius,
    overflow: Overflow,
    padding: Edges<Space>,
    children: Vec<Primitive<String>>,
) -> Primitive<String> {
    Primitive::from(DivProps {
        key: Some("box".into()),
        layout: Layout {
            axis: Axis::Vertical,
            padding,
            ..Layout::default()
        },
        overflow,
        look: Look {
            base: Style {
                border: Some(Color::Border),
                radius: Some(radius),
                ..Style::default()
            },
            ..Look::default()
        },
        children,
        ..DivProps::default()
    })
}

/// `tree`, a `div`, `width` by `height` points.
fn sized_to(tree: Primitive<String>, width: f32, height: f32) -> Primitive<String> {
    let Primitive::Div(mut props) = tree else {
        unreachable!("a test sizes only divs");
    };
    props.sizing.size = Dimensions {
        width: Size::Points(width),
        height: Size::Points(height),
    };
    Primitive::Div(props)
}

fn row(key: &str) -> Primitive<String> {
    list_entry(ListEntry::new(key, line("A row")))
}

#[gpui::test]
fn padding_around_a_selected_row_keeps_it_off_the_corners(cx: &mut TestAppContext) {
    let tree = rounded_box(
        Radius::Lg,
        Overflow::default(),
        Edges::all(Space::Points(4.0)),
        vec![row("row-1")],
    );
    let cx = draw(cx, selected(&["row-1"]), tree);
    assert_eq!(fill_corners(cx), Some([0.0; 4]));
}

#[gpui::test]
fn a_div_without_children_draws(cx: &mut TestAppContext) {
    let tree = rounded_box(
        Radius::Lg,
        Overflow::default(),
        Edges::default(),
        Vec::new(),
    );
    let cx = draw(cx, Rc::default(), tree);
    assert!(cx.debug_bounds("box").is_some());
}

/// A `div` 40 points high that fills with the selection colour, with
/// `radius` of its own. GPUI draws no corner larger than half the shorter
/// side.
fn filled(radius: Radius) -> Primitive<String> {
    Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(40.0),
            },
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                fill: Some(Color::Selection),
                radius: Some(radius),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    })
}

#[gpui::test]
fn a_child_with_a_rounder_radius_of_its_own_keeps_it(cx: &mut TestAppContext) {
    let tree = rounded_box(
        Radius::Lg,
        Overflow::default(),
        Edges::default(),
        vec![filled(Radius::Xl)],
    );
    let cx = draw(cx, Rc::default(), tree);
    assert_eq!(fill_corners(cx), Some([12.0; 4]));
}

#[gpui::test]
fn a_child_with_a_tighter_radius_of_its_own_takes_the_curve_it_stands_in(cx: &mut TestAppContext) {
    let tree = rounded_box(
        Radius::Lg,
        Overflow::default(),
        Edges::default(),
        vec![filled(Radius::Sm)],
    );
    let cx = draw(cx, Rc::default(), tree);
    assert_eq!(fill_corners(cx), Some([INNER; 4]));
}

#[gpui::test]
fn a_rounded_div_that_scrolls_leaves_its_first_row_square(cx: &mut TestAppContext) {
    let scrolls = Overflow {
        x: OverflowMode::Visible,
        y: OverflowMode::Scroll,
    };
    let tree = rounded_box(Radius::Lg, scrolls, Edges::default(), vec![row("row-1")]);
    let cx = draw(cx, selected(&["row-1"]), tree);
    assert_eq!(fill_corners(cx), Some([0.0; 4]));
}

#[gpui::test]
fn a_virtual_list_in_a_rounded_div_leaves_its_selected_row_square(cx: &mut TestAppContext) {
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 44.0,
        section_height: None,
        total: 3,
        offset: 0,
        rows: (1..=3).map(|n| row(&format!("row-{n}"))).collect(),
        sections: Vec::new(),
        placeholder: keyed(
            "placeholder",
            Sizing::default(),
            Overflow::default(),
            Vec::new(),
        ),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let tree = sized_to(
        rounded_box(
            Radius::Lg,
            Overflow::default(),
            Edges::default(),
            vec![list],
        ),
        200.0,
        100.0,
    );
    let host = selected(&["row-1"]);
    host.selected_row.set(Some(0));
    let cx = draw(cx, host, tree);
    cx.run_until_parked();
    assert_eq!(fill_corners(cx), Some([0.0; 4]));
}

#[gpui::test]
fn a_failed_picture_fills_the_box_it_is_the_only_child_of(cx: &mut TestAppContext) {
    let picture = Primitive::from(ImageProps {
        source: ImageSource::Key("shot".into()),
        alt: Alt::Decorative,
        fit: Default::default(),
    });
    let tree = sized_to(
        rounded_box(
            Radius::TwoXl,
            Overflow::default(),
            Edges::default(),
            vec![picture],
        ),
        100.0,
        80.0,
    );
    let host = Rc::new(TestHost {
        pictures_fail: true,
        ..TestHost::default()
    });
    let cx = draw(cx, host, tree);
    let placeholder = quad_radii(cx, |quad, theme| {
        quad.background.as_solid() == Some(style::colour(Color::Placeholder, theme))
    });
    assert_eq!(
        placeholder,
        Some([15.0; 4]),
        "the 16 point corner less its border"
    );
}
