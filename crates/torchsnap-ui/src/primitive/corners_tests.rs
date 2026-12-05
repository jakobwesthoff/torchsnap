// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rule of `corners.rs` without a window: which corners a `div` hands
//! on, which child takes them, and how an element is rounded to them.

use gpui::{AbsoluteLength, div};
use torchsnap_ui_kit::primitives::{
    ActionableProps, AnimateProps, DivProps, IconProps, ImageProps, MarkdownProps, OverlayProps,
    Sizing, TabgroupProps, TextProps, TimeProps, VirtualListProps,
};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::{Grid, Justify, Step, TrackMin, Tracks};
use torchsnap_ui_kit::{Actions, Dimensions, Edges, Icon};

use super::*;

/// The corners in points, clockwise from the top left.
type Radii = [f32; 4];

fn radii(corners: &Corners<Pixels>) -> Radii {
    [
        f32::from(corners.top_left),
        f32::from(corners.top_right),
        f32::from(corners.bottom_right),
        f32::from(corners.bottom_left),
    ]
}

fn all(points: f32) -> Corners<Pixels> {
    Corners::all(px(points))
}

fn style(radius: Option<Radius>, border: Edges<Option<Color>>) -> Style {
    Style {
        border,
        radius,
        ..Style::default()
    }
}

/// A border of `colour` on every side.
fn bordered() -> Edges<Option<Color>> {
    Edges::all(Some(Color::Border))
}

fn column() -> Layout {
    Layout {
        axis: Axis::Vertical,
        ..Layout::default()
    }
}

fn handed(layout: &Layout, style: &Style, inherited: &Corners<Pixels>) -> Radii {
    radii(&Handed::of_div(layout, style, inherited, &Metrics::standard()).inner)
}

/// What a `div` with `layout`, a radius of `radius` and a 1 point border
/// on every side hands on, nothing inherited.
fn handed_by(layout: &Layout, radius: Radius) -> Radii {
    handed(
        layout,
        &style(Some(radius), bordered()),
        &Corners::default(),
    )
}

fn space(points: f32) -> Edges<Space> {
    Edges::all(Space::Points(points))
}

// =========================================================
// What a div hands on
// =========================================================

#[test]
fn a_border_comes_off_the_radius() {
    assert_eq!(handed_by(&column(), Radius::Lg), [7.0; 4]);
}

#[test]
fn a_wider_border_comes_off_by_its_width() {
    let wide = Style {
        border_width: Some(2.0),
        ..style(Some(Radius::Lg), bordered())
    };
    assert_eq!(handed(&column(), &wide, &Corners::default()), [6.0; 4]);
}

#[test]
fn a_border_on_one_side_takes_off_only_at_the_corners_it_touches() {
    let left = Edges {
        left: Some(Color::Border),
        ..Edges::default()
    };
    let left_only = style(Some(Radius::Lg), left);
    assert_eq!(
        handed(&column(), &left_only, &Corners::default()),
        [7.0, 8.0, 8.0, 7.0]
    );
}

#[test]
fn a_clear_border_keeps_its_room() {
    let clear = Edges::all(Some(Color::Clear));
    let style = style(Some(Radius::Lg), clear);
    assert_eq!(handed(&column(), &style, &Corners::default()), [7.0; 4]);
}

#[test]
fn a_border_wider_than_the_curve_leaves_no_curve() {
    let thick = Style {
        border_width: Some(4.0),
        ..style(Some(Radius::Sm), bordered())
    };
    assert_eq!(handed(&column(), &thick, &Corners::default()), [0.0; 4]);
    let wide = Style {
        border_width: Some(4.0),
        ..style(None, bordered())
    };
    assert_eq!(handed(&column(), &wide, &all(3.0)), [0.0; 4]);
}

#[test]
fn a_box_without_a_radius_hands_nothing_when_it_inherited_nothing() {
    let plain = style(None, bordered());
    assert_eq!(handed(&column(), &plain, &Corners::default()), [0.0; 4]);
}

#[test]
fn a_full_radius_counts_as_none() {
    let full = style(Some(Radius::Full), bordered());
    assert_eq!(handed(&column(), &full, &Corners::default()), [0.0; 4]);
    assert_eq!(handed(&column(), &full, &all(7.0)), [6.0; 4]);
}

#[test]
fn a_box_hands_on_the_inherited_curve_less_its_border() {
    let plain = style(None, bordered());
    assert_eq!(handed(&column(), &plain, &all(7.0)), [6.0; 4]);
    let unbordered = style(None, Edges::default());
    assert_eq!(handed(&column(), &unbordered, &all(7.0)), [7.0; 4]);
}

#[test]
fn the_larger_of_the_own_and_the_inherited_radius_wins() {
    let small = style(Some(Radius::Sm), Edges::default());
    assert_eq!(handed(&column(), &small, &all(7.0)), [7.0; 4]);
    let large = style(Some(Radius::Xl), bordered());
    assert_eq!(handed(&column(), &large, &all(7.0)), [11.0; 4]);
}

#[test]
fn only_the_corners_that_were_inherited_grow_past_the_own_radius() {
    let own = style(Some(Radius::Md), Edges::default());
    let top = Corners {
        top_left: px(7.0),
        top_right: px(7.0),
        ..Corners::default()
    };
    assert_eq!(handed(&column(), &own, &top), [7.0, 7.0, 6.0, 6.0]);
}

#[test]
fn padding_next_to_a_corner_hands_nothing_there() {
    let top = Layout {
        padding: Edges {
            top: Space::Points(4.0),
            ..Edges::default()
        },
        ..column()
    };
    assert_eq!(handed_by(&top, Radius::Lg), [0.0, 0.0, 7.0, 7.0]);
    let left = Layout {
        padding: Edges {
            left: Space::Points(4.0),
            ..Edges::default()
        },
        ..column()
    };
    assert_eq!(handed_by(&left, Radius::Lg), [0.0, 7.0, 7.0, 0.0]);
    let all_round = Layout {
        padding: space(4.0),
        ..column()
    };
    assert_eq!(handed_by(&all_round, Radius::Lg), [0.0; 4]);
}

#[test]
fn a_share_of_the_parent_as_padding_counts_as_padding() {
    let share = Layout {
        padding: Edges::all(Space::Fraction(0.1)),
        ..column()
    };
    assert_eq!(handed_by(&share, Radius::Lg), [0.0; 4]);
}

#[test]
fn a_gap_changes_nothing() {
    let gapped = Layout {
        gap: Space::Points(8.0),
        row_gap: Some(Space::Points(8.0)),
        ..column()
    };
    assert_eq!(handed_by(&gapped, Radius::Lg), [7.0; 4]);
}

#[test]
fn free_room_along_the_axis_is_not_known_and_hands_on_all_the_same() {
    for justify in [
        Justify::Center,
        Justify::End,
        Justify::SpaceBetween,
        Justify::SpaceAround,
    ] {
        let layout = Layout {
            justify,
            ..column()
        };
        assert_eq!(handed_by(&layout, Radius::Lg), [7.0; 4], "{justify:?}");
    }
}

#[test]
fn children_that_do_not_stretch_stand_in_no_corner() {
    for align in [Align::Start, Align::Center, Align::End] {
        let layout = Layout { align, ..column() };
        assert_eq!(handed_by(&layout, Radius::Lg), [0.0; 4], "{align:?}");
    }
}

#[test]
fn a_wrapping_div_hands_nothing() {
    let wraps = Layout {
        wrap: true,
        ..Layout::default()
    };
    assert_eq!(handed_by(&wraps, Radius::Lg), [0.0; 4]);
}

#[test]
fn a_grid_hands_nothing() {
    let grid = Layout {
        display: Display::Grid(Grid {
            tracks: Tracks::Columns,
            count: 2,
            min: TrackMin::Zero,
        }),
        ..Layout::default()
    };
    assert_eq!(handed_by(&grid, Radius::Lg), [0.0; 4]);
}

// =========================================================
// Which child takes which corners
// =========================================================

/// A `div` that spans the box across both axes.
fn filling() -> Primitive<String> {
    Primitive::from(DivProps::default())
}

fn with_sizing(sizing: Sizing) -> Primitive<String> {
    Primitive::from(DivProps {
        sizing,
        ..DivProps::default()
    })
}

fn sized(width: Size, height: Size) -> Sizing {
    Sizing {
        size: Dimensions { width, height },
        ..Sizing::default()
    }
}

/// What the child at `position` of `count` takes of the corners `layout`
/// hands on, for a box of radius `Lg` with a 1 point border.
fn taken(layout: &Layout, position: usize, count: usize) -> Radii {
    let style = style(Some(Radius::Lg), bordered());
    let handed = Handed::of_div(layout, &style, &Corners::default(), &Metrics::standard());
    radii(&handed.for_child(&filling(), position, count))
}

#[test]
fn in_a_column_the_first_child_takes_the_top_and_the_last_the_bottom() {
    assert_eq!(taken(&column(), 0, 3), [7.0, 7.0, 0.0, 0.0]);
    assert_eq!(taken(&column(), 1, 3), [0.0; 4]);
    assert_eq!(taken(&column(), 2, 3), [0.0, 0.0, 7.0, 7.0]);
}

#[test]
fn in_a_row_the_first_child_takes_the_left_and_the_last_the_right() {
    let row = Layout::default();
    assert_eq!(taken(&row, 0, 3), [7.0, 0.0, 0.0, 7.0]);
    assert_eq!(taken(&row, 1, 3), [0.0; 4]);
    assert_eq!(taken(&row, 2, 3), [0.0, 7.0, 7.0, 0.0]);
}

#[test]
fn a_lone_child_takes_all_four_corners() {
    assert_eq!(taken(&column(), 0, 1), [7.0; 4]);
    assert_eq!(taken(&Layout::default(), 0, 1), [7.0; 4]);
}

#[test]
fn a_child_takes_only_the_corners_the_box_has_handed_on() {
    let padded = Layout {
        padding: Edges {
            top: Space::Points(4.0),
            ..Edges::default()
        },
        ..column()
    };
    assert_eq!(taken(&padded, 0, 2), [0.0; 4], "the first child's top");
    assert_eq!(taken(&padded, 1, 2), [0.0, 0.0, 7.0, 7.0]);
}

// =========================================================
// Which children can take corners
// =========================================================

fn actionable(child: Primitive<String>) -> Primitive<String> {
    Primitive::from(ActionableProps {
        key: "entry".into(),
        label: Line::new("Entry").expect("a test's line fits"),
        actions: Actions::new(),
        disabled: false,
        query_preview: None,
        child,
    })
}

fn animate(animation: Animation, child: Primitive<String>) -> Primitive<String> {
    Primitive::from(AnimateProps { animation, child })
}

fn tabgroup(child: Primitive<String>) -> Primitive<String> {
    Primitive::from(TabgroupProps {
        key: "tabs".into(),
        active: false,
        initial: None,
        child,
    })
}

fn image() -> Primitive<String> {
    Primitive::from(ImageProps {
        source: torchsnap_ui_kit::primitives::ImageSource::Key("shot".into()),
        alt: torchsnap_ui_kit::primitives::Alt::Decorative,
        fit: Default::default(),
    })
}

#[test]
fn a_div_fills_across_unless_its_size_or_maximum_there_limits_it() {
    for width in [Size::Auto, Size::Fraction(1.0)] {
        let child = with_sizing(sized(width, Size::Points(20.0)));
        assert!(fills_across(&child, Axis::Vertical), "{width:?}");
    }
    for width in [Size::Points(100.0), Size::Fraction(0.5)] {
        let child = with_sizing(sized(width, Size::Auto));
        assert!(!fills_across(&child, Axis::Vertical), "{width:?}");
    }
    let capped = with_sizing(Sizing {
        max: Dimensions {
            width: Size::Points(200.0),
            height: Size::Auto,
        },
        ..Sizing::default()
    });
    assert!(!fills_across(&capped, Axis::Vertical));
    let capped_by_share = with_sizing(Sizing {
        max: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Auto,
        },
        ..Sizing::default()
    });
    assert!(fills_across(&capped_by_share, Axis::Vertical));
}

#[test]
fn in_a_row_the_height_decides() {
    let tall = with_sizing(sized(Size::Points(100.0), Size::Auto));
    assert!(fills_across(&tall, Axis::Horizontal));
    assert!(!fills_across(&tall, Axis::Vertical));
    let short = with_sizing(sized(Size::Auto, Size::Points(20.0)));
    assert!(!fills_across(&short, Axis::Horizontal));
    let capped = with_sizing(Sizing {
        max: Dimensions {
            width: Size::Auto,
            height: Size::Points(20.0),
        },
        ..Sizing::default()
    });
    assert!(!fills_across(&capped, Axis::Horizontal));
}

#[test]
fn an_actionable_a_tabgroup_and_a_pulse_are_judged_by_their_child() {
    let narrow = || with_sizing(sized(Size::Points(100.0), Size::Auto));
    let wraps: [fn(Primitive<String>) -> Primitive<String>; 3] = [actionable, tabgroup, |child| {
        animate(Animation::Pulse, child)
    }];
    for wrap in wraps {
        assert!(fills_across(&wrap(filling()), Axis::Vertical));
        assert!(!fills_across(&wrap(narrow()), Axis::Vertical));
    }
    let nested = actionable(tabgroup(animate(Animation::Pulse, filling())));
    assert!(fills_across(&nested, Axis::Vertical));
}

#[test]
fn an_image_fills_across() {
    assert!(fills_across(&image(), Axis::Vertical));
    assert!(fills_across(&image(), Axis::Horizontal));
}

#[test]
fn a_spin_a_slide_and_the_leaves_fill_nothing() {
    let text: Primitive<String> = Primitive::from(TextProps::default());
    let icon = Primitive::from(IconProps {
        icon: Icon::HeroIcon("clipboard".into()),
        size: Default::default(),
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: Line::new("Rows").expect("a test's line fits"),
        row_height: 20.0,
        section_height: None,
        total: None,
        offset: 0,
        rows: Default::default(),
        sections: Vec::new(),
        placeholder: filling(),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let overlay = Primitive::from(OverlayProps {
        label: Line::new("Confirm").expect("a test's line fits"),
        dismiss: None,
        child: filling(),
    });
    let others = [
        ("spin", animate(Animation::Spin, filling())),
        ("slide", animate(Animation::Slide, filling())),
        ("text", text),
        ("icon", icon),
        ("time", Primitive::from(TimeProps::default())),
        ("markdown", Primitive::from(MarkdownProps::default())),
        ("virtual list", list),
        ("overlay", overlay),
    ];
    for (name, child) in others {
        for axis in [Axis::Vertical, Axis::Horizontal] {
            assert!(!fills_across(&child, axis), "{name} in {axis:?}");
        }
    }
}

#[test]
fn a_child_that_does_not_fill_across_takes_no_corner() {
    let style = style(Some(Radius::Lg), bordered());
    let handed = Handed::of_div(&column(), &style, &Corners::default(), &Metrics::standard());
    let narrow = with_sizing(sized(Size::Points(100.0), Size::Auto));
    assert_eq!(radii(&handed.for_child(&narrow, 0, 1)), [0.0; 4]);
    let text: Primitive<String> = Primitive::from(TextProps::default());
    assert_eq!(radii(&handed.for_child(&text, 0, 1)), [0.0; 4]);
}

#[test]
fn the_default_hands_nothing_to_any_child() {
    let handed = Handed::default();
    assert_eq!(radii(&handed.for_child(&filling(), 0, 1)), [0.0; 4]);
}

// =========================================================
// Rounding an element
// =========================================================

/// The corner radii `element` carries, in points, `None` where it has
/// none.
fn corners_of<E: Styled>(mut element: E) -> [Option<f32>; 4] {
    let set = &element.style().corner_radii;
    let points = |corner: Option<AbsoluteLength>| match corner {
        Some(AbsoluteLength::Pixels(pixels)) => Some(f32::from(pixels)),
        _ => None,
    };
    [
        points(set.top_left),
        points(set.top_right),
        points(set.bottom_right),
        points(set.bottom_left),
    ]
}

fn rounded(radius: Option<Radius>, inherited: &Corners<Pixels>) -> [Option<f32>; 4] {
    corners_of(round(div(), radius, inherited, &Metrics::standard()))
}

#[test]
fn an_element_with_no_inherited_corner_is_left_as_it_is() {
    assert_eq!(rounded(None, &Corners::default()), [None; 4]);
    assert_eq!(
        rounded(Some(Radius::Lg), &Corners::default()),
        [None; 4],
        "its own radius is the look's to apply"
    );
}

#[test]
fn an_inherited_corner_rounds_an_element_without_a_radius() {
    let top_left = Corners {
        top_left: px(7.0),
        ..Corners::default()
    };
    assert_eq!(
        rounded(None, &top_left),
        [Some(7.0), None, None, None],
        "only the corner it stands in"
    );
}

#[test]
fn the_larger_of_the_own_and_the_inherited_corner_is_drawn() {
    let top_left = Corners {
        top_left: px(7.0),
        ..Corners::default()
    };
    assert_eq!(
        rounded(Some(Radius::Md), &top_left),
        [Some(7.0), None, None, None],
        "a 6 point radius gives way to the 7 point curve"
    );
    assert_eq!(
        rounded(Some(Radius::Lg), &top_left),
        [Some(8.0), None, None, None],
        "an 8 point radius is rounder than the curve it stands in"
    );
}

#[test]
fn a_full_radius_is_left_alone() {
    assert_eq!(rounded(Some(Radius::Full), &all(7.0)), [None; 4]);
}

#[test]
fn a_look_in_a_state_hands_on_what_the_state_draws() {
    // The selected look of a row sets a left border of 2 points and no
    // radius of its own: it hands on the inherited curve less that.
    let selected = Style {
        border: Edges {
            left: Some(Color::Accent(Step::of(9))),
            ..Edges::default()
        },
        border_width: Some(2.0),
        ..Style::default()
    };
    assert_eq!(
        handed(&Layout::default(), &selected, &all(7.0)),
        [5.0, 7.0, 7.0, 5.0]
    );
}
