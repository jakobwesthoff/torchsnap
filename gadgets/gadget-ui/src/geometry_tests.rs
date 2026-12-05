// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the collection geometry: heights of rows, headers and cell
//! rows, the items a range of heights holds, and the moves of the
//! selection through a grid.

use crate::geometry::{
    Aspect, At, CellSize, CollectionGeometry, GridGeometry, LayoutGeometry, MAX_COLUMNS, Move,
    RowSize, SectionSpan, SplitRoom, split_room,
};
use crate::layout::{GRID_INSET, ROW_HEIGHT, SECTION_HEADER_HEIGHT};

fn flat(count: u32) -> Vec<SectionSpan> {
    vec![SectionSpan {
        titled: false,
        count,
    }]
}

fn titled(counts: &[u32]) -> Vec<SectionSpan> {
    counts
        .iter()
        .map(|&count| SectionSpan {
            titled: true,
            count,
        })
        .collect()
}

fn rows(sections: &[SectionSpan], size: RowSize) -> CollectionGeometry {
    CollectionGeometry::new(sections, LayoutGeometry::Rows(size))
}

/// A grid of square cells with `columns` columns of 64 points.
fn grid(sections: &[SectionSpan], columns: u32) -> CollectionGeometry {
    let grid = GridGeometry::fit(64.0 * columns as f32, CellSize::Small, Aspect::Square);
    assert_eq!(grid.columns, columns);
    CollectionGeometry::new(sections, LayoutGeometry::Grid(grid))
}

// --- sizes -------------------------------------------------------------------

#[test]
fn the_row_classes_are_56_76_and_96_points() {
    assert_eq!(RowSize::Single.points(), ROW_HEIGHT);
    assert_eq!(RowSize::Single.points(), 56.0);
    assert_eq!(RowSize::Double.points(), 76.0);
    assert_eq!(RowSize::Triple.points(), 96.0);
    assert_eq!(RowSize::default(), RowSize::Single);
}

#[test]
fn a_grid_fits_as_many_columns_as_cells_of_its_class_and_shares_the_width() {
    let launcher = 680.0 - 2.0 * GRID_INSET;
    assert_eq!(launcher, 656.0);

    let small = GridGeometry::fit(launcher, CellSize::Small, Aspect::Square);
    assert_eq!(small.columns, 10);
    assert!((small.cell_width - 65.6).abs() < 1e-4, "{small:?}");
    assert_eq!(small.cell_height, small.cell_width);

    assert_eq!(
        GridGeometry::fit(launcher, CellSize::Medium, Aspect::Square).columns,
        5
    );
    assert_eq!(
        GridGeometry::fit(launcher, CellSize::Large, Aspect::Square).columns,
        3
    );
    assert_eq!(
        GridGeometry::fit(40.0, CellSize::Small, Aspect::Square).columns,
        1,
        "a pane narrower than a cell still shows one column"
    );
    assert_eq!(
        GridGeometry::fit(2000.0, CellSize::Small, Aspect::Square).columns,
        MAX_COLUMNS
    );
    assert_eq!(MAX_COLUMNS, 12);
    assert_eq!(
        GridGeometry::fit(0.0, CellSize::Small, Aspect::Square).columns,
        1
    );
    assert_eq!(
        GridGeometry::fit(f32::NAN, CellSize::Small, Aspect::Square).columns,
        1
    );
}

#[test]
fn the_aspect_sets_a_cell_s_height_from_its_width() {
    let landscape = GridGeometry::fit(120.0, CellSize::Medium, Aspect::Landscape);
    assert_eq!(landscape.cell_height, 90.0);
    let portrait = GridGeometry::fit(120.0, CellSize::Medium, Aspect::Portrait);
    assert_eq!(portrait.cell_height, 160.0);
}

// --- positions ---------------------------------------------------------------

#[test]
fn a_flat_list_puts_each_item_one_row_below_the_last() {
    for (size, height) in [
        (RowSize::Single, 56.0),
        (RowSize::Double, 76.0),
        (RowSize::Triple, 96.0),
    ] {
        let geometry = rows(&flat(100), size);
        assert_eq!(geometry.item_top(0), 0.0, "{size:?}");
        assert_eq!(geometry.item_top(71), 71.0 * height, "{size:?}");
        assert_eq!(geometry.total_height(), 100.0 * height, "{size:?}");
        assert_eq!(geometry.total(), 100);
    }
}

#[test]
fn each_titled_section_adds_its_header_above_its_items() {
    let geometry = rows(&titled(&[3, 3, 3]), RowSize::Single);
    assert_eq!(SECTION_HEADER_HEIGHT, 28.0);
    assert_eq!(geometry.item_top(0), 28.0);
    assert_eq!(geometry.item_top(3), 2.0 * 28.0 + 3.0 * 56.0);
    assert_eq!(geometry.item_top(6), 3.0 * 28.0 + 6.0 * 56.0);
    assert_eq!(geometry.total_height(), 3.0 * 28.0 + 9.0 * 56.0);
    assert_eq!(
        geometry.item_top(9),
        geometry.total_height(),
        "past the end is the bottom"
    );
}

#[test]
fn an_untitled_run_before_the_first_section_has_no_header() {
    let mut sections = flat(2);
    sections.extend(titled(&[2]));
    let geometry = rows(&sections, RowSize::Single);
    assert_eq!(geometry.item_top(1), 56.0);
    assert_eq!(geometry.item_top(2), 2.0 * 56.0 + 28.0);
}

#[test]
fn every_section_of_a_grid_starts_a_new_cell_row() {
    let geometry = grid(&titled(&[23, 4]), 10);
    let row = 64.0;
    assert_eq!(geometry.row_of(22), (2, 2), "23 cells take three rows");
    assert_eq!(geometry.item_top(20), 28.0 + 2.0 * row);
    assert_eq!(geometry.row_of(23), (3, 0), "the next section starts a row");
    assert_eq!(geometry.item_top(23), 2.0 * 28.0 + 3.0 * row);
    assert_eq!(geometry.total_height(), 2.0 * 28.0 + 4.0 * row);
}

#[test]
fn item_at_names_the_header_or_the_row_at_a_height() {
    let geometry = rows(&titled(&[2, 2]), RowSize::Single);
    assert_eq!(geometry.item_at(0.0), Some(At::Header(0)));
    assert_eq!(geometry.item_at(27.9), Some(At::Header(0)));
    assert_eq!(geometry.item_at(28.0), Some(At::Item(0)));
    assert_eq!(geometry.item_at(28.0 + 56.0), Some(At::Item(1)));
    assert_eq!(geometry.item_at(28.0 + 112.0), Some(At::Header(1)));
    assert_eq!(geometry.item_at(2.0 * 28.0 + 112.0), Some(At::Item(2)));
    assert_eq!(geometry.item_at(geometry.total_height()), None);
    assert_eq!(geometry.item_at(-1.0), None);

    let geometry = grid(&flat(25), 10);
    assert_eq!(
        geometry.item_at(64.0 * 2.5),
        Some(At::Item(20)),
        "a grid names the first cell of the row"
    );
}

#[test]
fn items_in_gives_the_items_whose_rows_meet_the_range() {
    assert_eq!(rows(&flat(100), RowSize::Single).items_in(0.0..448.0), 0..8);
    assert_eq!(
        rows(&flat(100), RowSize::Double).items_in(0.0..448.0),
        0..6,
        "448 / 76 = 5.9, the sixth row shows in part"
    );
    let geometry = rows(&flat(100), RowSize::Single);
    assert_eq!(geometry.items_in(30.0..100.0), 0..2);
    assert_eq!(geometry.items_in(56.0..112.0), 1..2);
    assert_eq!(geometry.items_in(5000.0..9000.0), 89..100);
    assert_eq!(geometry.items_in(9000.0..9500.0), 100..100);

    let sectioned = rows(&titled(&[2, 2]), RowSize::Single);
    assert_eq!(sectioned.items_in(0.0..20.0), 0..0, "only a header in view");
    assert_eq!(sectioned.items_in(100.0..150.0), 1..2, "a row and a header");
    assert_eq!(sectioned.items_in(0.0..sectioned.total_height()), 0..4);

    let grid = grid(&flat(25), 10);
    assert_eq!(grid.items_in(0.0..64.0), 0..10);
    assert_eq!(grid.items_in(100.0..140.0), 10..25);
}

#[test]
fn an_empty_collection_has_no_height_and_no_items() {
    let geometry = rows(&[], RowSize::Single);
    assert_eq!(geometry.total_height(), 0.0);
    assert_eq!(geometry.items_in(0.0..448.0), 0..0);
    assert_eq!(geometry.item_at(0.0), None);
    assert_eq!(geometry.down(0), Move::Stay);
    assert_eq!(geometry.up(0), Move::Stay);
    assert_eq!(geometry.page_down(0, 448.0), Move::Stay);
}

#[test]
fn a_section_without_items_takes_only_its_header() {
    let geometry = rows(&titled(&[1, 0, 1]), RowSize::Single);
    assert_eq!(geometry.item_top(1), 3.0 * 28.0 + 56.0);
    assert_eq!(geometry.down(0), Move::To(1));
    assert_eq!(geometry.up(1), Move::To(0));
}

#[test]
fn a_page_holds_the_rows_that_fit_and_at_least_one() {
    assert_eq!(rows(&flat(100), RowSize::Single).page_items(448.0), 8);
    assert_eq!(rows(&flat(100), RowSize::Double).page_items(448.0), 5);
    assert_eq!(rows(&flat(100), RowSize::Single).page_items(10.0), 1);
    assert_eq!(grid(&flat(100), 10).page_items(448.0), 70);
}

// --- moves -------------------------------------------------------------------

#[test]
fn up_and_down_keep_the_column_and_clamp_into_a_shorter_row() {
    let geometry = grid(&flat(25), 10);
    assert_eq!(geometry.down(3), Move::To(13));
    assert_eq!(geometry.up(13), Move::To(3));
    assert_eq!(geometry.down(17), Move::To(24), "row 3 has five cells");
    assert_eq!(geometry.down(24), Move::Stay, "the last row");
    assert_eq!(geometry.up(3), Move::Above, "the first row");
}

#[test]
fn up_and_down_cross_into_the_neighbouring_section() {
    let geometry = grid(&titled(&[13, 12]), 10);
    assert_eq!(
        geometry.down(5),
        Move::To(12),
        "the second row holds three cells"
    );
    assert_eq!(
        geometry.down(12),
        Move::To(15),
        "column 2 of the next section"
    );
    assert_eq!(geometry.down(11), Move::To(14), "column 1");
    assert_eq!(
        geometry.up(18),
        Move::To(12),
        "the last row of the section above is short"
    );
    assert_eq!(geometry.up(14), Move::To(11));
    assert_eq!(geometry.up(0), Move::Above);
}

#[test]
fn a_list_moves_one_row_at_a_time() {
    let geometry = rows(&titled(&[2, 2]), RowSize::Single);
    assert_eq!(geometry.down(1), Move::To(2));
    assert_eq!(geometry.up(2), Move::To(1));
    assert_eq!(geometry.up(0), Move::Above);
    assert_eq!(geometry.down(3), Move::Stay);
}

#[test]
fn left_and_right_step_one_item_across_rows_and_sections_and_stop_at_the_ends() {
    let geometry = grid(&titled(&[13, 12]), 10);
    assert_eq!(geometry.right(9), Move::To(10));
    assert_eq!(geometry.right(12), Move::To(13), "into the next section");
    assert_eq!(geometry.left(13), Move::To(12));
    assert_eq!(geometry.left(0), Move::Stay);
    assert_eq!(geometry.right(24), Move::Stay);
}

#[test]
fn a_page_moves_by_the_rows_that_fit_and_keeps_the_column() {
    let list = rows(&flat(100), RowSize::Single);
    assert_eq!(list.page_down(0, 448.0), Move::To(8));
    assert_eq!(
        list.page_down(95, 448.0),
        Move::To(99),
        "clamped to the end"
    );
    assert_eq!(list.page_up(20, 448.0), Move::To(12));
    assert_eq!(list.page_up(3, 448.0), Move::To(0), "clamped to the start");
    assert_eq!(list.page_up(0, 448.0), Move::Above);
    assert_eq!(
        list.page_down(0, 10.0),
        Move::To(1),
        "a page smaller than a row moves one row"
    );

    let grid = grid(&flat(100), 10);
    assert_eq!(grid.page_down(3, 448.0), Move::To(73), "seven rows of 64");
    assert_eq!(grid.page_up(73, 448.0), Move::To(3));
}

#[test]
fn a_page_counts_a_crossed_header_by_its_height() {
    // Eight rows of 56 fill 448; crossing one header of 28 leaves room
    // for seven rows only.
    let geometry = rows(&titled(&[4, 20]), RowSize::Single);
    assert_eq!(geometry.page_down(0, 448.0), Move::To(7));
    assert_eq!(geometry.page_up(11, 448.0), Move::To(4));
}

// --- the room of a split below other content -----------------------------------

#[test]
fn the_split_takes_the_room_the_content_above_leaves() {
    let rows = LayoutGeometry::Rows(RowSize::Single);
    assert_eq!(
        split_room(448.0, 100.0, rows),
        SplitRoom {
            above: 100.0,
            pane: 348.0
        }
    );
    assert_eq!(
        split_room(448.0, 0.0, rows),
        SplitRoom {
            above: 0.0,
            pane: 448.0
        }
    );
}

#[test]
fn the_list_pane_keeps_one_row_of_its_class_and_the_content_above_is_clipped() {
    let rows = LayoutGeometry::Rows(RowSize::Double);
    assert_eq!(
        split_room(448.0, 900.0, rows),
        SplitRoom {
            above: 448.0 - RowSize::Double.points(),
            pane: RowSize::Double.points()
        }
    );
    let grid = LayoutGeometry::Grid(GridGeometry::fit(656.0, CellSize::Large, Aspect::Portrait));
    let LayoutGeometry::Grid(cells) = grid else {
        unreachable!("built as a grid");
    };
    assert_eq!(split_room(448.0, 448.0, grid).pane, cells.cell_height);
}

#[test]
fn a_room_below_one_row_goes_to_the_pane_alone() {
    let rows = LayoutGeometry::Rows(RowSize::Single);
    assert_eq!(
        split_room(40.0, 30.0, rows),
        SplitRoom {
            above: 0.0,
            pane: 40.0
        }
    );
}
