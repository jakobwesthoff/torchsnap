// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Modifiers, TestAppContext, point};

use super::*;
use crate::a11y::{Accessible, Role};
use crate::test_support::{laid_out_height, probe};

#[test]
fn a_row_is_a_list_option_named_by_its_title_and_subtitle() {
    let row = ListRow::new("row", "Safari").subtitle("/Applications/Safari.app");
    assert_eq!(
        row.accessible(),
        Accessible::labelled(Role::ListBoxOption, "Safari, /Applications/Safari.app")
            .selected(false)
    );
    let plain = ListRow::new("row", "Safari");
    assert_eq!(
        plain.accessible(),
        Accessible::labelled(Role::ListBoxOption, "Safari").selected(false)
    );
}

#[test]
fn a_muted_title_is_said_like_any_title() {
    let row = ListRow::new("row", "Untitled")
        .muted_title(true)
        .subtitle("Added today");
    assert_eq!(
        row.accessible(),
        Accessible::labelled(Role::ListBoxOption, "Untitled, Added today").selected(false)
    );
}

#[test]
fn the_selected_row_is_reported_selected() {
    let row = ListRow::new("row", "Safari");
    assert!(!row.is_selected());
    let row = row.selected(true);
    assert!(row.is_selected());
    assert_eq!(row.accessible().selected, Some(true));
}

#[gpui::test]
fn a_row_is_as_high_with_and_without_subtitle(cx: &mut TestAppContext) {
    let plain = laid_out_height(cx, || {
        ListRow::new("row", "Safari")
            .icon(Icon::fallback().list_box())
            .into_any_element()
    });
    assert_eq!(plain, ListRow::HEIGHT);
    let with_subtitle = laid_out_height(cx, || {
        ListRow::new("row", "Safari")
            .title_matches(vec![0, 1])
            .subtitle("/Applications/Safari.app")
            .subtitle_matches(vec![14])
            .icon(Icon::fallback().list_box())
            .selected(true)
            .into_any_element()
    });
    assert_eq!(with_subtitle, ListRow::HEIGHT);
}

#[test]
fn the_height_classes_are_56_76_and_96_points() {
    assert_eq!(RowHeight::Single.points(), ListRow::HEIGHT);
    assert_eq!(RowHeight::Single.points(), 56.0);
    assert_eq!(RowHeight::Double.points(), 76.0);
    assert_eq!(RowHeight::Triple.points(), 96.0);
    assert_eq!(
        [RowHeight::Single, RowHeight::Double, RowHeight::Triple].map(RowHeight::subtitle_lines),
        [1, 2, 3]
    );
}

#[gpui::test]
fn a_row_takes_the_height_of_its_class(cx: &mut TestAppContext) {
    for height in [RowHeight::Single, RowHeight::Double, RowHeight::Triple] {
        for subtitle in [
            None,
            Some("A subtitle long enough to need several lines of the row"),
        ] {
            let laid = laid_out_height(cx, move || {
                ListRow::new("row", "Meeting notes")
                    .when_some(subtitle, |row, subtitle| row.subtitle(subtitle))
                    .icon(Icon::fallback().list_box())
                    .spoken_accessory("5 min ago", div().child("5 min ago"))
                    .height(height)
                    .into_any_element()
            });
            assert_eq!(laid, height.points(), "{height:?} {subtitle:?}");
        }
    }
}

#[test]
fn a_spoken_accessory_joins_the_label_and_a_plain_one_does_not() {
    let row = ListRow::new("row", "2+2")
        .subtitle("4")
        .accessory(Icon::fallback().list_box())
        .spoken_accessory("5 min ago", div().child("5 min ago"));
    assert_eq!(
        row.accessible(),
        Accessible::labelled(Role::ListBoxOption, "2+2, 4, 5 min ago").selected(false)
    );
}

#[gpui::test]
fn accessories_keep_the_row_height(cx: &mut TestAppContext) {
    let height = laid_out_height(cx, || {
        ListRow::new("row", "2+2")
            .subtitle("4")
            .icon(Icon::fallback().list_box())
            .spoken_accessory("5 min ago", div().child("5 min ago"))
            .spoken_accessory("beta", div().child("beta"))
            .accessory(Icon::fallback().list_box())
            .into_any_element()
    });
    assert_eq!(height, ListRow::HEIGHT);
}

/// The accessories stand at the row's right edge, after the text, so a
/// long title is cut before it reaches them.
#[gpui::test]
fn accessories_stand_right_of_the_text(cx: &mut TestAppContext) {
    let (row, cx) = probe(cx, || {
        ListRow::new("row", "A title long enough to need the whole row and more")
            .spoken_accessory(
                "5 min ago",
                div()
                    .debug_selector(|| "accessory".into())
                    .child("5 min ago"),
            )
            .into_any_element()
    });
    let accessory = cx
        .debug_bounds("accessory")
        .expect("the accessory is drawn");
    assert!(accessory.right() <= row.right());
    assert!(accessory.left() > row.center().x);
}

#[gpui::test]
fn clicks_and_mouse_moves_reach_their_handlers(cx: &mut TestAppContext) {
    let clicks = Rc::new(Cell::new(0));
    let moves = Rc::new(Cell::new(0));
    let (bounds, cx) = probe(cx, {
        let (clicks, moves) = (clicks.clone(), moves.clone());
        move || {
            let (clicks, moves) = (clicks.clone(), moves.clone());
            ListRow::new("row", "Safari")
                .icon(Icon::fallback().list_box())
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                .on_mouse_move(move |_, _, _| moves.set(moves.get() + 1))
                .into_any_element()
        }
    });
    let inside = bounds.center();
    cx.simulate_mouse_move(inside, None, Modifiers::none());
    assert!(moves.get() > 0);
    cx.simulate_click(inside, Modifiers::none());
    assert_eq!(clicks.get(), 1);

    // Outside the row neither handler runs.
    let moves_before = moves.get();
    let outside = point(bounds.center().x, bounds.bottom() + px(20.));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    cx.simulate_click(outside, Modifiers::none());
    assert_eq!((moves.get(), clicks.get()), (moves_before, 1));
}
