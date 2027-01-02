// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a view's selection goes and when the view hears of it.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::launcher::FakeLauncher;
use crate::windows::launcher::keys::LEFT_RIGHT_TAKEN;
use crate::windows::launcher::{CHANGE_DELAY, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::time::Duration;
use torchsnap_gadget_ui::Effect;
use torchsnap_ui_kit::components::{List, ListEntry, list, list_entry};
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Primitive, Slot};

// =========================================================
// The selection and its rest
// =========================================================

#[gpui::test]
fn the_selection_starts_on_the_first_row_moves_through_the_rows_and_resets_per_query(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));

    cx.simulate_keystrokes("down");
    type_query(&launcher, "=a", cx);
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("result"),
        "a new query"
    );
}

#[gpui::test]
fn the_selection_follows_its_key_across_trees_and_a_gone_key_clamps_by_place(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));

    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["avocado", "apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("banana"),
        "same key"
    );

    port.deliver(1, tree_update(1, 3, calc_tree(&["kiwi", "lime"], false), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("lime"),
        "the third row is gone: the last one"
    );
}

/// Keys are unique only among siblings, so the view hears the key path of
/// the stop the selection rests in beside the key.
#[gpui::test]
fn the_selection_a_view_hears_names_its_stop_s_key_path(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        told_selections(&port),
        [Some(("fruit".to_owned(), "result".to_owned()))]
    );
}

/// A `select` that names a stop's key path selects in that stop, past an
/// earlier one that holds the same key.
#[gpui::test]
fn a_select_that_names_a_stop_selects_there(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let pear = || {
        row(
            "pear",
            "pear",
            Actions::new().primary("Paste", "paste".to_owned()),
        )
    };
    let first = || {
        row(
            "first",
            "first",
            Actions::new().primary("Paste", "first".to_owned()),
        )
    };
    let two = checked(column(vec![
        rows_list("left", vec![first(), pear()]),
        rows_list("right", vec![first(), pear()]),
    ]));
    port.deliver(
        1,
        view_update(1, 2, Some(two), Vec::new(), Origin::Launcher),
    );
    cx.run_until_parked();
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            3,
            None,
            vec![Effect::Select(torchsnap_gadget_ui::SelectTarget::in_stop(
                "right", "pear",
            ))],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    let in_list = |key_path: &str, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher.view.as_ref()?.keyboard.selected_key_in(key_path)
        })
    };
    assert_eq!(in_list("right", cx).as_deref(), Some("pear"));
    assert_eq!(
        in_list("left", cx).as_deref(),
        Some("first"),
        "left keeps its row"
    );
}

#[gpui::test]
fn the_selection_reaches_a_subscribed_view_after_it_rested_50_ms(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], true), 0),
    );
    cx.run_until_parked();
    port.views.take_send_stamps();
    port.views.take_calls();
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the first subscribed tree hears where the selection is"
    );

    cx.simulate_keystrokes("down");
    cx.executor()
        .advance_clock(SELECTION_DELAY - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(selections(&port).is_empty(), "not before the rest");
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "a newer move restarts the rest: {sent:?}");
    assert_eq!(sent[0].0.as_deref(), Some("banana"));
    assert!(sent[0].1.is_some(), "the move's stamp");

    // A tree that keeps the key says nothing; one that drops it clamps
    // and tells the view.
    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["apple", "banana"], true), 0),
    );
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
    port.deliver(1, tree_update(1, 3, calc_tree(&["apple"], true), 0));
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selections(&port), [(Some("apple".to_owned()), None)]);
}

#[gpui::test]
fn a_view_that_does_not_subscribe_hears_no_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
}

#[gpui::test]
fn typing_a_new_query_tells_a_subscribed_view_the_first_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);
    cx.simulate_keystrokes("down down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selections(&port)[0].0.as_deref(), Some("banana"));

    type_query(&launcher, "=ch", cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the new query put the selection back on the first row"
    );
}

#[gpui::test]
fn page_up_moves_the_selection_back_by_the_rows_in_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    arrow_down_to(30, &launcher, cx);
    let page = visible(&launcher, "view:1/letters", cx).len() as u32;
    assert!(page > 1, "the view shows a few rows: {page}");

    press(cx, "pageup");

    assert_eq!(selected_index(&launcher, cx), Some(30 - page));
}

// =========================================================
// The selection that counts
// =========================================================

/// Two lists side by side: `left` of `l0` to `l4`, which only open, and
/// `right` of `r0` to `r4`, which also delete. The left one is active.
/// They take the whole area, so each has room under its rows.
fn two_lists() -> Arc<ViewTree> {
    let list_of = |key: &str, prefix: &str, delete: bool| {
        let rows = (0..5)
            .map(|n| opening_row(&format!("{prefix}{n}"), delete))
            .collect();
        pane(rows_list(key, rows))
    };
    let mut side_by_side = DivProps {
        children: vec![list_of("left", "l", false), list_of("right", "r", true)],
        ..DivProps::default()
    };
    side_by_side.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    side_by_side.sizing.grow = 1.0;
    side_by_side.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    checked(Tree::from(side_by_side))
}

/// The renderer's path of the right list of [`two_lists`].
const RIGHT: &str = "view:1/#0/#1/right";

/// A launcher on `=` showing [`two_lists`], laid out and past any dwell,
/// with the selection told to a view that asks for it.
fn on_two_lists<'a>(
    port: &Arc<FakeLauncher>,
    subscribes: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, (two_lists(), subscribes), 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    port.views.take_send_stamps();
    (launcher, cx)
}

#[gpui::test]
fn the_view_hears_the_selection_of_the_second_list_tab_put_the_focus_on(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    tab(cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let told = selections(&port);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        told[0].0.as_deref(),
        Some("r0"),
        "the focus move put the selection that counts on the right list"
    );
    assert!(
        told[0].1.is_some(),
        "Tab is the user's move, so it is stamped"
    );

    press(cx, "down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0.as_deref(), Some("r1"));
}

/// A point in the right list of [`two_lists`] below its last row, where no
/// entry is.
fn below_the_right_lists_rows(cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    let last_row = cx.debug_bounds("r4").expect("the last row is drawn");
    gpui::point(last_row.center().x, last_row.bottom() + gpui::px(20.0))
}

#[gpui::test]
fn a_click_that_focuses_a_list_without_an_entry_tells_the_view_its_selection(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    let empty_area = below_the_right_lists_rows(cx);

    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    let told = selections(&port);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0.as_deref(), Some("r0"));
    assert!(
        told[0].1.is_some(),
        "the click is the user's move, so it is stamped as Tab's is"
    );

    press(cx, "down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].0.as_deref(),
        Some("r1"),
        "the arrows move the list the click focused"
    );
}

#[gpui::test]
fn a_click_on_the_focused_list_tells_the_view_nothing_again(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_two_lists(&port, true, cx);
    let empty_area = below_the_right_lists_rows(cx);
    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);

    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert_eq!(selections(&port), []);
}

#[gpui::test]
fn a_click_on_the_active_list_that_changes_no_counted_stop_is_no_move(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    let last_row = cx.debug_bounds("l4").expect("the last row is drawn");

    cx.simulate_click(
        gpui::point(last_row.center().x, last_row.bottom() + gpui::px(20.0)),
        gpui::Modifiers::none(),
    );

    assert!(
        !launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .is_some_and(|open| open.selection_moved)
        }),
        "the left list is the active stop, its selection did not change"
    );
}

#[gpui::test]
fn a_tab_onto_another_stop_counts_as_the_users_move_and_one_onto_the_active_stop_does_not(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    let moved = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .is_some_and(|open| open.selection_moved)
        })
    };

    tab(cx);
    assert!(
        !moved(&launcher, cx),
        "the left list is the active stop, its selection did not change"
    );

    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    assert!(
        moved(&launcher, cx),
        "the right list's selection counts now"
    );
}

#[gpui::test]
fn the_focus_the_next_tree_takes_away_tells_the_view_the_selection_that_counts_again(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    tab(cx);
    tab(cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);

    // A tree without the right list takes the focus away from it.
    let left_only = checked(Tree::from(DivProps {
        children: vec![pane(rows_list(
            "left",
            (0..5)
                .map(|n| opening_row(&format!("l{n}"), false))
                .collect(),
        ))],
        ..DivProps::default()
    }));
    port.deliver(1, tree_update(1, 2, (left_only, true), 0));
    settle(cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert!(field_focused(&launcher, cx));
    let told = selections(&port);
    assert_eq!(
        told.last().and_then(|(key, _)| key.as_deref()),
        Some("l0"),
        "the active stop's selection counts again: {told:?}"
    );
}

#[gpui::test]
fn the_delete_key_runs_on_the_row_of_the_focused_second_list(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    tab(cx);
    tab(cx);
    press(cx, "down");
    assert!(
        context_has(cx, slots::slot_context_key(Slot::Delete)),
        "the focused row fills Delete, the active one does not"
    );

    press(cx, "cmd-backspace");

    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/right/r1".to_owned(), Slot::Delete)]
    );
    assert_eq!(selected_in(&launcher, RIGHT, cx).as_deref(), Some("r1"));
}

/// A list keyed `rows` of three rows above a grid keyed `emoji` of 30
/// cells; the list is the active stop.
fn list_above_grid() -> Arc<ViewTree> {
    let rows = (0..3)
        .map(|n| opening_row(&format!("r{n}"), false))
        .collect();
    let cells: Vec<_> = (0..30)
        .map(|n| opening_row(&format!("e{n}"), false))
        .collect();
    let grid = torchsnap_ui_kit::components::grid(torchsnap_ui_kit::components::Grid::new(
        "emoji",
        Line::sanitized("Emoji"),
        60.0,
        1.0,
        cells,
    ));
    checked(column(vec![pane(rows_list("rows", rows)), pane(grid)]))
}

#[gpui::test]
fn a_focused_grid_that_is_not_the_active_stop_takes_left_and_right(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, (list_above_grid(), false), 0));
    settle(cx);
    const GRID: &str = "view:1/#0/#1/emoji";
    tab(cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(GRID));
    assert!(context_has(cx, LEFT_RIGHT_TAKEN));

    press(cx, "right");

    assert_eq!(selected_in(&launcher, GRID, cx).as_deref(), Some("e1"));
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("r0"),
        "the active list stayed"
    );
}

// =========================================================
// UI tree paths
// =========================================================

#[test]
fn node_at_finds_a_node_by_its_ui_tree_path_and_a_row_by_its_place() {
    let row = |key: &str| list_entry::<String>(ListEntry::new(key, Line::sanitized(key)));
    let mut rows = list(List::new(
        "rows",
        Line::sanitized("Rows"),
        vec![row("a"), row("b")],
    ));
    if let Primitive::VirtualList(props) = &mut rows {
        props.offset = 40;
        props.total = 100;
    }
    let tree = Primitive::from(DivProps {
        children: vec![rows],
        ..DivProps::default()
    });
    assert_eq!(node_at(&tree, "/#0"), Some(&tree));
    assert_eq!(node_at(&tree, "/#0/rows/b"), Some(&row("b")));
    assert_eq!(node_at(&tree, "/#0/rows/c"), None);
    assert_eq!(node_at(&tree, "/#1"), None);
}

// =========================================================
// What a frame of the view shares
// =========================================================

/// A move event of the pointer at (`x`, `y`) over the fruit row `key` of
/// session 1.
fn point_at(launcher: &Entity<Launcher>, key: &str, x: f32, y: f32, cx: &mut VisualTestContext) {
    let path = format!("view:1/fruit/{key}");
    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(1),
            &path,
            gpui::point(gpui::px(x), gpui::px(y)),
            None,
            cx,
        );
    });
}

// =========================================================
// The pointer
// =========================================================

#[gpui::test]
fn a_move_event_at_the_same_position_leaves_the_selection_the_keyboard_set(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));

    // The list scrolled under the still pointer: cherry is under it now.
    point_at(&launcher, "cherry", 10.0, 10.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_move_to_a_new_position_over_another_actionable_selects_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");

    point_at(&launcher, "cherry", 10.0, 40.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
}

#[gpui::test]
fn a_move_inside_the_actionable_the_pointer_is_over_leaves_the_keyboards_selection(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");

    point_at(&launcher, "apple", 12.0, 11.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_new_tree_lets_the_next_move_select_what_is_under_the_pointer(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");
    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["apple", "banana", "cherry"], false), 0),
    );
    settle(cx);

    point_at(&launcher, "apple", 12.0, 11.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
}
