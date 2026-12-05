// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A child's place in its parent: a grid child's span and start on the
//! axis of the parent's tracks, and the sizing of a `div` under an
//! `actionable` or an `animate`, which take it over for their own element.

use torchsnap_ui_kit::tokens::{Animation, Display, Grid, TrackMin, Tracks};

use super::*;

/// A `div` keyed `key`, 20 points high, spanning `span` tracks from line
/// `start`.
fn placed(key: &str, span: u16, start: Option<u16>) -> Primitive<String> {
    let sizing = Sizing {
        size: Dimensions {
            width: Size::Auto,
            height: Size::Points(20.0),
        },
        span,
        start,
        ..Sizing::default()
    };
    keyed(key, sizing, Overflow::default(), Vec::new())
}

/// A grid of three columns 300 points wide, its rows 10 points apart,
/// holding `children`.
fn three_columns(children: Vec<Primitive<String>>) -> Primitive<String> {
    Primitive::from(DivProps {
        key: Some("grid".into()),
        layout: Layout {
            display: Display::Grid(Grid {
                tracks: Tracks::Columns,
                count: 3,
                min: TrackMin::Zero,
            }),
            row_gap: Some(torchsnap_ui_kit::Space::Points(10.0)),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(300.0),
                height: Size::Auto,
            },
            ..Sizing::default()
        },
        children,
        ..DivProps::default()
    })
}

fn bounds(cx: &mut VisualTestContext, key: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(key).expect("laid out")
}

#[gpui::test]
fn a_span_and_a_start_place_a_grid_child_along_the_columns_only(cx: &mut TestAppContext) {
    let tree = three_columns(vec![
        placed("wide", 2, None),
        placed("beside", 1, None),
        placed("third", 1, Some(3)),
    ]);
    let cx = draw(cx, Rc::default(), tree);
    let (grid, wide, beside, third) = (
        bounds(cx, "grid"),
        bounds(cx, "wide"),
        bounds(cx, "beside"),
        bounds(cx, "third"),
    );
    assert_eq!(wide.size.width, px(200.0), "two of three columns");
    assert_eq!(beside.origin, wide.origin + gpui::point(px(200.0), px(0.0)));
    // `start: 3` is the third column of the next row, not the third row.
    assert_eq!(third.origin.x - grid.origin.x, px(200.0));
    assert_eq!(third.origin.y - grid.origin.y, px(30.0), "row 2");
    assert_eq!(grid.size.height, px(50.0), "two rows of 20 and a gap");
}

/// An actionable keyed `key` around `child`.
fn around(key: &str, child: Primitive<String>) -> Primitive<String> {
    Primitive::from(ActionableProps {
        key: key.into(),
        label: line("Around"),
        actions: Actions::new().primary("Open", "open".to_owned()),
        disabled: false,
        query_preview: None,
        child,
    })
}

/// A `div` keyed "grows", 20 points high, that takes the free room.
fn growing() -> Primitive<String> {
    let sizing = Sizing {
        grow: 1.0,
        size: Dimensions {
            width: Size::Auto,
            height: Size::Points(20.0),
        },
        ..Sizing::default()
    };
    keyed("grows", sizing, Overflow::default(), Vec::new())
}

/// A row 200 points wide of `first` and a `div` of 50 points that does
/// not shrink, so every point the row lacks comes off `first`.
fn row_of(first: Primitive<String>) -> Primitive<String> {
    let fixed = Sizing {
        shrink: 0.0,
        ..width(50.0)
    };
    let fixed = keyed("fixed", fixed, Overflow::default(), Vec::new());
    keyed("row", width(200.0), Overflow::default(), vec![first, fixed])
}

#[gpui::test]
fn a_growing_div_under_an_actionable_takes_the_free_room_of_a_flex_row(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), row_of(around("button", growing())));
    assert_eq!(laid_out_width(cx, "grows"), 150.0);
    assert_eq!(laid_out_width(cx, "button"), 150.0, "and the actionable");
}

#[gpui::test]
fn a_growing_div_under_a_pulse_takes_the_free_room_of_a_flex_row(cx: &mut TestAppContext) {
    let pulse = Primitive::from(AnimateProps {
        animation: Animation::Pulse,
        child: growing(),
    });
    let cx = draw(cx, Rc::default(), row_of(pulse));
    assert_eq!(laid_out_width(cx, "grows"), 150.0);
}

#[gpui::test]
fn a_spanning_actionable_cell_takes_two_columns(cx: &mut TestAppContext) {
    let tree = three_columns(vec![
        around("button", placed("wide", 2, None)),
        placed("beside", 1, None),
    ]);
    let cx = draw(cx, Rc::default(), tree);
    assert_eq!(bounds(cx, "wide").size.width, px(200.0));
    assert_eq!(bounds(cx, "wide").size.height, px(20.0));
    assert_eq!(
        bounds(cx, "beside").origin.x - bounds(cx, "grid").origin.x,
        px(200.0)
    );
}

#[gpui::test]
fn a_div_under_an_actionable_keeps_a_share_of_the_parent(cx: &mut TestAppContext) {
    let half = Sizing {
        size: Dimensions {
            width: Size::Fraction(0.5),
            height: Size::Points(20.0),
        },
        ..Sizing::default()
    };
    let tree = row_of(around(
        "button",
        keyed("half", half, Overflow::default(), Vec::new()),
    ));
    let cx = draw(cx, Rc::default(), tree);
    assert_eq!(laid_out_width(cx, "half"), 100.0);
}

/// `min.width: 0` on a text's row lets it shrink below its text and cut
/// it; under an actionable the room comes from the actionable's own
/// element, so the minimum has to reach it.
#[gpui::test]
fn a_zero_minimum_under_an_actionable_lets_the_row_shrink(cx: &mut TestAppContext) {
    let wide = keyed("content", width(300.0), Overflow::default(), Vec::new());
    let shrinks = Sizing {
        min: Dimensions {
            width: Size::Points(0.0),
            height: Size::Auto,
        },
        ..Sizing::default()
    };
    let label = Primitive::from(DivProps {
        key: Some("label".into()),
        sizing: shrinks,
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Visible,
        },
        children: vec![wide],
        ..DivProps::default()
    });
    let cx = draw(cx, Rc::default(), row_of(around("button", label)));
    assert_eq!(laid_out_width(cx, "label"), 150.0);
}

#[gpui::test]
fn a_start_in_a_grid_of_rows_counts_rows(cx: &mut TestAppContext) {
    let grid = |children| {
        Primitive::from(DivProps {
            key: Some("grid".into()),
            layout: Layout {
                display: Display::Grid(Grid {
                    tracks: Tracks::Rows,
                    count: 2,
                    min: TrackMin::Zero,
                }),
                ..Layout::default()
            },
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(100.0),
                    height: Size::Points(100.0),
                },
                ..Sizing::default()
            },
            children,
            ..DivProps::default()
        })
    };
    let second = keyed(
        "second",
        Sizing {
            start: Some(2),
            ..width(40.0)
        },
        Overflow::default(),
        Vec::new(),
    );
    let cx = draw(cx, Rc::default(), grid(vec![second]));
    let (grid, second) = (bounds(cx, "grid"), bounds(cx, "second"));
    assert_eq!(second.origin.y - grid.origin.y, px(50.0), "the second row");
    assert_eq!(second.origin.x, grid.origin.x, "the first column");
}

#[gpui::test]
fn a_sliding_band_spans_the_columns_its_div_names(cx: &mut TestAppContext) {
    let band = Sizing {
        size: Dimensions {
            width: Size::Fraction(0.4),
            height: Size::Points(20.0),
        },
        span: 2,
        ..Sizing::default()
    };
    let slide = Primitive::from(AnimateProps {
        animation: Animation::Slide,
        child: keyed("band", band, Overflow::default(), Vec::new()),
    });
    let tree = three_columns(vec![slide, placed("beside", 1, None)]);
    let cx = draw(cx, Rc::default(), tree);
    assert_eq!(
        bounds(cx, "beside").origin.x - bounds(cx, "grid").origin.x,
        px(200.0),
        "the slide's track takes two columns"
    );
    assert_eq!(
        bounds(cx, "band").size.width,
        px(80.0),
        "the band keeps its share of the track"
    );
}

#[gpui::test]
fn a_div_without_a_parent_grid_ignores_its_span(cx: &mut TestAppContext) {
    let row = keyed(
        "row",
        width(200.0),
        Overflow::default(),
        vec![placed("first", 2, Some(3)), placed("second", 1, None)],
    );
    let cx = draw(cx, Rc::default(), row);
    // A flex row lays both out by their content, side by side from the
    // start, as if neither named a span or a start.
    assert_eq!(bounds(cx, "first").origin.x, bounds(cx, "row").origin.x);
    assert_eq!(bounds(cx, "first").origin.y, bounds(cx, "second").origin.y);
}
