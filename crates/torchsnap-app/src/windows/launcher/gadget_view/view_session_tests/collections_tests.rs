// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Long lists with their excerpts, and grids.

use super::super::*;
use super::support::*;
use crate::ports::launcher::CollectionExcerpt;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::Launcher;
use crate::windows::launcher::keys::LEFT_RIGHT_TAKEN;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::{Actions, Primitive};

// =========================================================
// A long list
// =========================================================

/// The excerpts the launcher asked for since the last look.
fn excerpts_asked(port: &FakeLauncher) -> Vec<CollectionExcerpt> {
    port.calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Excerpt(_, excerpt) => Some(excerpt),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn moving_near_the_held_edge_asks_once_for_an_excerpt_around_what_shows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    assert!(
        excerpts_asked(&port).is_empty(),
        "the top of the list is held"
    );

    arrow_down_to(49, &launcher, cx);

    let asked = excerpts_asked(&port);
    let [excerpt] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };
    assert_eq!(excerpt.key_path, "letters");
    assert!(excerpt.start <= excerpt.visible.start, "{excerpt:?}");
    assert!(
        excerpt.start + excerpt.count >= excerpt.visible.end,
        "{excerpt:?}"
    );
    assert_eq!(
        excerpt.count,
        3 * excerpt.visible.len() as u32,
        "a page on each side"
    );
    // The arrow brings the row in flush with the list's bottom edge, so it
    // is the last row in view.
    assert_eq!(
        excerpt.selected,
        Some(format!("l{}", excerpt.visible.end - 1)),
        "the ask names the row selected then, which the arrow brought in at the bottom: {excerpt:?}"
    );

    // The same visible rows ask nothing again until a tree answers.
    settle(cx);
    assert!(excerpts_asked(&port).is_empty());
}

/// Presses PageDown until the active list selects a row past the 50 the
/// first excerpt holds.
fn page_past_the_excerpt(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u32 {
    for _ in 0..50 {
        if let Some(index) = selected_index(launcher, cx).filter(|index| *index >= 50) {
            return index;
        }
        press(cx, "pagedown");
        settle(cx);
    }
    panic!("PageDown never left the excerpt");
}

#[gpui::test]
fn a_row_the_tree_does_not_hold_is_selected_by_its_place_and_binds_when_its_excerpt_arrives(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    let place = page_past_the_excerpt(&launcher, cx);
    assert_eq!(selected(&launcher, cx), None, "the row has no key yet");
    port.calls();
    press(cx, "enter");
    assert!(
        activations(&port.calls()).is_empty(),
        "a row not held runs nothing"
    );

    port.deliver(1, tree_update(1, 2, letters_tree(place - 10, 50), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx),
        Some(format!("l{place}")),
        "the excerpt holds the row now"
    );
}

#[gpui::test]
fn an_excerpt_that_no_longer_holds_the_selected_item_keeps_its_place_and_tells_nothing(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    press(cx, "down down down down down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("l5"));
    port.calls();

    port.deliver(1, tree_update(1, 2, letters_tree(100, 50), 0));
    cx.run_until_parked();
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selected_index(&launcher, cx), Some(5));
    assert!(
        selections(&port).is_empty(),
        "an excerpt move tells the view nothing"
    );

    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("Loading (6/10000)"),
        "the item outside the excerpt keeps an option at its place"
    );

    press(cx, "down");
    assert_eq!(
        selected_index(&launcher, cx),
        Some(6),
        "the arrow moves from the item's place"
    );
}

#[gpui::test]
fn a_tree_of_an_older_query_asks_for_no_excerpt(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    type_query(&launcher, "=l7", cx);
    port.calls();
    // The tree answers the query before "l7", and the rows it shows are
    // far from the ones it holds.
    port.deliver(1, tree_update(1, 2, letters_tree(5_000, 50), 0));
    settle(cx);
    assert!(
        visible(&launcher, "view:1/letters", cx).end < 5_000,
        "the rows in view are not held"
    );
    assert!(excerpts_asked(&port).is_empty());
}

#[gpui::test]
fn after_a_short_excerpt_the_next_ask_starts_at_the_first_visible_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    arrow_down_to(49, &launcher, cx);
    let asked = excerpts_asked(&port);
    let [first] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };

    // The gadget sends fewer rows than asked, ending above the last row
    // in view.
    let delivered = first.visible.start + 2 - first.start;
    port.deliver(
        1,
        tree_update(1, 2, letters_tree(first.start, delivered), 0),
    );
    settle(cx);

    let asked = excerpts_asked(&port);
    let [second] = &asked[..] else {
        panic!("one ask after the short excerpt: {asked:?}");
    };
    assert_eq!(
        second.start, second.visible.start,
        "the ask starts at the first visible row, with no page above"
    );
    assert!(second.start > first.start);
    assert_eq!(second.count, first.count, "with the same count");

    port.deliver(
        1,
        tree_update(1, 3, letters_tree(second.start, second.count), 0),
    );
    settle(cx);
    let shown = visible(&launcher, "view:1/letters", cx);
    assert!(
        second.start <= shown.start && shown.end <= second.start + second.count,
        "every row in view arrived within two calls: {shown:?}"
    );
}

#[gpui::test]
fn a_list_whose_excerpt_holds_every_item_asks_for_no_excerpt(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let fruit: Vec<String> = (0..60).map(|n| format!("f{n}")).collect();
    let fruit: Vec<&str> = fruit.iter().map(String::as_str).collect();
    port.deliver(1, tree_update(1, 1, calc_tree(&fruit, false), 0));
    settle(cx);

    arrow_down_to(60, &launcher, cx);

    assert!(excerpts_asked(&port).is_empty());
}

#[gpui::test]
fn the_page_and_cell_keys_before_the_first_tree_leave_the_selection_unset(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.calls();
    assert_eq!(selected(&launcher, cx), None);

    press(cx, "pagedown");
    press(cx, "pageup");
    let stamp = stamp_of(&launcher, 0, cx);
    for step in [ViewSelectionMove::Left, ViewSelectionMove::Right] {
        launcher.update(cx, |launcher, cx| {
            launcher.move_view_selection(step, stamp, None, cx)
        });
    }

    assert_eq!(selected(&launcher, cx), None);
    assert!(
        sends(&port.calls()).is_empty(),
        "a move to nowhere tells the view nothing"
    );
}

#[gpui::test]
fn each_long_list_asks_for_its_own_excerpt_by_its_key_path(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(two_long_lists()), None, None, 0));
    settle(cx);
    assert!(excerpts_asked(&port).is_empty(), "both tops are held");

    arrow_down_in("view:1/#0/#0/left", 49, &launcher, cx);
    let key_paths: Vec<String> = excerpts_asked(&port)
        .into_iter()
        .map(|excerpt| excerpt.key_path)
        .collect();
    assert_eq!(key_paths, ["left"], "only the list that moved asks");

    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/right")
    );
    arrow_down_in("view:1/#0/#1/right", 49, &launcher, cx);
    let key_paths: Vec<String> = excerpts_asked(&port)
        .into_iter()
        .map(|excerpt| excerpt.key_path)
        .collect();
    assert_eq!(key_paths, ["right"]);
}

// =========================================================
// A grid
// =========================================================

#[gpui::test]
fn arrows_move_through_a_grid_by_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 3 * 20, cx);
    let cell = |n: u32| Some(format!("e{n}"));
    assert_eq!(selected(&launcher, cx), cell(0));

    press(cx, "left");
    assert_eq!(selected(&launcher, cx), cell(0), "left of the first cell");
    press(cx, "right");
    assert_eq!(selected(&launcher, cx), cell(1));
    press(cx, "down");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns + 1),
        "down keeps the column"
    );
    press(cx, "left left");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns - 1),
        "left crosses into the row above"
    );
    press(cx, "up");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns - 1),
        "up from the first row stays"
    );
}

#[gpui::test]
fn down_stays_on_a_grids_last_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 0, cx);
    port.deliver(1, tree_update(1, 2, grid_tree(3 * columns as usize), 0));
    settle(cx);
    press(cx, "down down down");
    assert_eq!(
        selected(&launcher, cx),
        Some(format!("e{}", 2 * columns)),
        "down stays on the last row"
    );
}

#[gpui::test]
fn a_page_key_in_a_grid_keeps_the_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 400, cx);
    press(cx, "right right right pagedown");

    let key = selected(&launcher, cx).expect("a cell is selected");
    let index: u32 = key[1..].parse().expect("a cell key");
    assert!(index > 3, "the page moved: {key}");
    assert_eq!(index % columns, 3, "the column stayed: {key}");
}

#[gpui::test]
fn a_grid_of_columns_takes_left_and_right_from_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, _) = on_grid(&port, 30, cx);
    let context = launcher.update_in(cx, |launcher, window, _| launcher.key_context(window));
    assert!(context.contains(LEFT_RIGHT_TAKEN));
}

#[gpui::test]
fn a_list_leaves_left_and_right_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    let context = launcher.update_in(cx, |launcher, window, _| launcher.key_context(window));
    assert!(!context.contains(LEFT_RIGHT_TAKEN), "a list has one column");

    press(cx, "right");

    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("l0"),
        "right moved a list's selection instead of the caret"
    );
}

#[gpui::test]
fn a_grid_and_a_list_give_the_card_the_same_height(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, _) = on_grid(&port, 200, cx);
    let with_grid = launcher.read_with(cx, |launcher, _| launcher.window_height());

    port.deliver(1, tree_update(1, 2, letters_tree(0, 50), 0));
    settle(cx);

    let with_list = launcher.read_with(cx, |launcher, _| launcher.window_height());
    assert_eq!(with_grid, with_list);
}

// =========================================================
// Stops, the focus and the pointer
// =========================================================

/// Two lists side by side, keyed `left` and `right`, of 1 000 letters
/// each, of which the tree holds the first 50.
fn two_long_lists() -> Arc<ViewTree> {
    let letters = |key: &str| {
        let rows = (0..50)
            .map(|n| {
                let row_key = format!("{key}{n}");
                row(&row_key, &row_key, Actions::new())
            })
            .collect();
        let mut letters = rows_list(key, rows);
        if let Primitive::VirtualList(props) = &mut letters {
            props.total = 1_000;
        }
        pane(letters)
    };
    let mut side_by_side = DivProps {
        children: vec![letters("left"), letters("right")],
        ..DivProps::default()
    };
    side_by_side.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    side_by_side.sizing.grow = 1.0;
    side_by_side.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    checked(Tree::from(side_by_side))
}

/// Presses Down until the list at the renderer's `path` selects row
/// `index`, drawing each frame, so the list scrolls along.
fn arrow_down_in(path: &str, index: u32, launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    let row = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.keyboard.selected_rows().get(path).copied())
        })
    };
    while row(launcher, cx).is_some_and(|at| at < index) {
        press(cx, "down");
        settle(cx);
    }
    assert_eq!(row(launcher, cx), Some(index));
}
