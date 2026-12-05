// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::layout::row::Row;
use crate::test_support::{laid_out_height, probe};

#[gpui::test]
fn a_one_line_note_is_its_line_and_a_rows_padding_twice_high(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        RowNote::new("note", "Could not save", gpui::black()).into_any_element()
    });
    assert_eq!(height, RowNote::LINE_HEIGHT + 2.0 * Row::PADDING_Y);
}

#[gpui::test]
fn a_longer_note_wraps_onto_more_lines(cx: &mut TestAppContext) {
    let long = "The shortcut is taken by another app, so Torchsnap cannot register it \
                    for itself until that app lets go of it again.";
    let height = laid_out_height(cx, move || {
        RowNote::new("note", long, gpui::black()).into_any_element()
    });
    assert!(height > RowNote::LINE_HEIGHT + 2.0 * Row::PADDING_Y);
}

#[gpui::test]
fn the_text_sits_a_rows_padding_below_the_top_and_above_the_bottom(cx: &mut TestAppContext) {
    let (note, cx) = probe(cx, || {
        RowNote::new("note", "Could not save", gpui::black()).into_any_element()
    });
    let text = cx
        .debug_bounds(RowNote::TEXT_SELECTOR)
        .expect("the note marks its text");
    assert_eq!(f32::from(text.top() - note.top()), Row::PADDING_Y);
    assert_eq!(f32::from(note.bottom() - text.bottom()), Row::PADDING_Y);
}
