// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Bounds, point, px, size};
use torchsnap_ui_kit::primitives::*;
use torchsnap_ui_kit::text::{Block as TextBlock, Line};

use super::*;
use crate::primitive::report::CollectionFrame;

type Tree = Primitive<String>;

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

fn text(text: &str) -> Tree {
    Tree::from(TextProps {
        text: TextBlock::new(text).expect("a test's block fits"),
        ..TextProps::default()
    })
}

fn entry(key: &str) -> Tree {
    Tree::from(ActionableProps {
        key: key.into(),
        label: line(key),
        actions: torchsnap_ui_kit::Actions::new(),
        disabled: false,
        query_preview: None,
        child: text(key),
    })
}

fn div(key: Option<&str>, children: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        key: key.map(Into::into),
        children,
        ..DivProps::default()
    })
}

fn tabgroup(key: &str, members: &[&str]) -> Tree {
    Tree::from(TabgroupProps {
        key: key.into(),
        active: false,
        initial: None,
        child: div(None, members.iter().map(|key| entry(key)).collect()),
    })
}

/// A list keyed `key` of `total` rows, of which the tree holds `keys` from
/// `offset` on.
fn list(key: &str, total: u32, offset: u32, keys: &[&str]) -> Tree {
    Tree::from(VirtualListProps {
        key: key.into(),
        label: line("Rows"),
        row_height: 24.0,
        section_height: None,
        total: Some(total),
        offset,
        rows: keys.iter().map(|key| entry(key)).collect(),
        sections: Vec::new(),
        placeholder: text(""),
        scroll_x: false,
        reading: false,
        active: false,
    })
}

fn parsed(_: &str, source: &TextBlock) -> Option<Arc<torchsnap_markdown::Document>> {
    Some(Arc::new(torchsnap_markdown::parse(source)))
}

fn settled(tree: &Tree) -> Keyboard {
    let mut keyboard = Keyboard::new("view");
    keyboard.settle(tree, &parsed, false);
    keyboard
}

fn key_of_current(keyboard: &Keyboard, stop: usize) -> Option<String> {
    keyboard.current(stop).and_then(|current| current.key)
}

fn bounds(x: f32, y: f32) -> Bounds<gpui::Pixels> {
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(40.0), px(20.0)),
    }
}

/// A report that lays the members of `group` out in one row.
fn row_report(paths: &[&str]) -> FrameReport {
    let report = FrameReport::default();
    for (n, path) in paths.iter().enumerate() {
        report.laid_out((*path).into(), bounds(50.0 * n as f32, 0.0));
    }
    report
}

// ---- settling ---------------------------------------------------------------

#[test]
fn a_new_keyboard_selects_the_first_member_of_every_stop() {
    let tree = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 10, 0, &["r0", "r1"]),
        ],
    );
    let keyboard = settled(&tree);
    assert_eq!(keyboard.active(), Some(0));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("a"));
    let row = keyboard.current(1).expect("the list selects a row");
    assert_eq!(
        (row.key.as_deref(), row.stop_key_path.as_str()),
        (Some("r0"), "root/rows")
    );
    assert_eq!(row.path.as_ref(), "view/root/rows/r0");
}

#[test]
fn a_second_list_marked_active_takes_the_field_s_keys_on_its_own_rows() {
    let Primitive::VirtualList(mut second) = list("second", 10, 0, &["s0", "s1"]) else {
        unreachable!("`list` builds a list");
    };
    second.active = true;
    let tree = div(
        Some("root"),
        vec![
            list("first", 10, 0, &["f0", "f1"]),
            Primitive::VirtualList(second),
        ],
    );
    let mut keyboard = settled(&tree);
    assert_eq!(keyboard.active(), Some(1));
    let report = FrameReport::default();
    report.record_collection(
        "view/root/second",
        CollectionFrame {
            columns: 1,
            visible: 0..2,
        },
    );
    assert!(keyboard.move_in(1, Arrow::Down, &report));
    assert_eq!(key_of_current(&keyboard, 1).as_deref(), Some("s1"));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("f0"));
}

#[test]
fn the_selection_follows_its_key_into_a_new_tree() {
    let report = row_report(&["view/root/tools/#0/a", "view/root/tools/#0/b"]);
    let mut keyboard = settled(&div(Some("root"), vec![tabgroup("tools", &["a", "b"])]));
    assert!(keyboard.move_in(0, Arrow::Right, &report));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));

    // A new member before it: the selection stays on "b".
    let grown = div(Some("root"), vec![tabgroup("tools", &["new", "a", "b"])]);
    keyboard.settle(&grown, &parsed, false);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));
}

#[test]
fn a_gone_member_leaves_the_selection_at_its_place_clamped() {
    let report = row_report(&[
        "view/root/tools/#0/a",
        "view/root/tools/#0/b",
        "view/root/tools/#0/c",
    ]);
    let mut keyboard = settled(&div(
        Some("root"),
        vec![tabgroup("tools", &["a", "b", "c"])],
    ));
    keyboard.move_in(0, Arrow::Right, &report);
    keyboard.move_in(0, Arrow::Right, &report);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c"));

    keyboard.settle(
        &div(Some("root"), vec![tabgroup("tools", &["a", "b"])]),
        &parsed,
        false,
    );
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));
}

#[test]
fn a_selection_lives_under_its_stop_s_key_path_not_its_position() {
    let report = row_report(&["view/root/tools/#0/a", "view/root/tools/#0/b"]);
    let mut keyboard = settled(&div(Some("root"), vec![tabgroup("tools", &["a", "b"])]));
    keyboard.move_in(0, Arrow::Right, &report);

    // An unkeyed text before the group shifts its position, not its key
    // path.
    let shifted = div(
        Some("root"),
        vec![text("note"), tabgroup("tools", &["a", "b"])],
    );
    keyboard.settle(&shifted, &parsed, false);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));
}

#[test]
fn reset_selects_the_first_member_again() {
    let report = row_report(&["view/root/tools/#0/a", "view/root/tools/#0/b"]);
    let tree = div(Some("root"), vec![tabgroup("tools", &["a", "b"])]);
    let mut keyboard = settled(&tree);
    keyboard.move_in(0, Arrow::Right, &report);
    keyboard.settle(&tree, &parsed, true);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("a"));
}

/// A tabgroup keyed `key` of `members` that starts on `initial`.
fn tabgroup_on(key: &str, members: &[&str], initial: &str) -> Tree {
    Tree::from(TabgroupProps {
        key: key.into(),
        active: false,
        initial: Some(initial.into()),
        child: div(None, members.iter().map(|key| entry(key)).collect()),
    })
}

#[test]
fn a_group_starts_on_its_initial_member_and_returns_to_it_on_reset() {
    let report = row_report(&[
        "view/root/buttons/#0/cancel",
        "view/root/buttons/#0/confirm",
    ]);
    let tree = div(
        Some("root"),
        vec![tabgroup_on("buttons", &["cancel", "confirm"], "confirm")],
    );
    let mut keyboard = settled(&tree);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("confirm"));

    // A new tree keeps what the user selected; a reset starts over on it.
    assert!(keyboard.move_in(0, Arrow::Left, &report));
    keyboard.settle(&tree, &parsed, false);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("cancel"));
    keyboard.settle(&tree, &parsed, true);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("confirm"));
}

#[test]
fn an_initial_key_that_names_no_member_starts_on_the_first() {
    let tree = div(
        Some("root"),
        vec![tabgroup_on("tools", &["a", "b"], "gone")],
    );
    assert_eq!(key_of_current(&settled(&tree), 0).as_deref(), Some("a"));
}

#[test]
fn a_row_keeps_its_key_across_a_moved_window_and_its_index_without_it() {
    let mut keyboard = settled(&list("rows", 1_000, 0, &["r0", "r1", "r2"]));
    let report = FrameReport::default();
    keyboard.move_in(0, Arrow::Down, &report);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("r1"));

    // The excerpt moved, the row is still held: its key finds it.
    keyboard.settle(&list("rows", 1_000, 1, &["r1", "r2", "r3"]), &parsed, false);
    let row = keyboard.current(0).expect("a row");
    assert_eq!(row.key.as_deref(), Some("r1"));
    assert_eq!(row.path.as_ref(), "view/rows/r1");

    // An excerpt without it: the index stays and the key is unknown.
    keyboard.settle(&list("rows", 1_000, 500, &["r500"]), &parsed, false);
    let row = keyboard.current(0).expect("a row");
    assert_eq!(row.key, None);
    assert_eq!(
        keyboard
            .selected_rows()
            .values()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
}

// ---- moves ------------------------------------------------------------------

#[test]
fn a_group_moves_to_its_neighbour_and_stays_at_its_edge() {
    let report = row_report(&["view/root/tools/#0/a", "view/root/tools/#0/b"]);
    let mut keyboard = settled(&div(Some("root"), vec![tabgroup("tools", &["a", "b"])]));
    assert!(
        !keyboard.move_in(0, Arrow::Left, &report),
        "no member left of the first"
    );
    assert!(keyboard.move_in(0, Arrow::Right, &report));
    assert!(!keyboard.move_in(0, Arrow::Right, &report));
    assert_eq!(
        keyboard.takes(0, &report),
        Arrows {
            up_down: false,
            left_right: true
        }
    );
}

#[test]
fn a_group_whose_members_were_not_laid_out_keeps_its_selection() {
    let mut keyboard = settled(&div(Some("root"), vec![tabgroup("tools", &["a", "b"])]));
    assert!(!keyboard.move_in(0, Arrow::Right, &FrameReport::default()));
    assert_eq!(
        keyboard.takes(0, &FrameReport::default()),
        Arrows::default()
    );
}

#[test]
fn a_grid_walks_its_cells_by_its_columns() {
    let cells: Vec<String> = (0..12).map(|n| format!("c{n}")).collect();
    let keys: Vec<&str> = cells.iter().map(String::as_str).collect();
    let grid = Tree::from(VirtualGridProps {
        key: "grid".into(),
        label: line("Cells"),
        min_cell_width: 40.0,
        aspect: 1.0,
        total: None,
        offset: 0,
        cells: keys.iter().map(|key| entry(key)).collect(),
        placeholder: text(""),
        active: false,
    });
    let mut keyboard = settled(&grid);
    let report = FrameReport::default();
    report.collection_drawn(
        "view/grid".into(),
        CollectionFrame {
            columns: 4,
            visible: 0..8,
        },
    );
    assert_eq!(
        keyboard.takes(0, &report),
        Arrows {
            up_down: true,
            left_right: true
        }
    );
    keyboard.move_in(0, Arrow::Down, &report);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c4"));
    keyboard.move_in(0, Arrow::Right, &report);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c5"));
    // A page is the eight cells in view.
    keyboard.page(0, true, &report);
    assert_eq!(
        key_of_current(&keyboard, 0).as_deref(),
        Some("c11"),
        "clamped to the last"
    );
    keyboard.page(0, false, &report);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c3"));
}

#[test]
fn page_keys_take_a_group_to_its_last_and_first_member() {
    let mut keyboard = settled(&div(
        Some("root"),
        vec![tabgroup("tools", &["a", "b", "c"])],
    ));
    let report = FrameReport::default();
    assert!(keyboard.page(0, true, &report));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c"));
    assert!(keyboard.page(0, false, &report));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("a"));
}

// ---- select and restore -----------------------------------------------------

#[test]
fn select_key_selects_in_the_first_stop_that_holds_it_and_keeps_the_active_one() {
    let tree = div(
        Some("root"),
        vec![
            list("rows", 3, 0, &["x", "y", "z"]),
            tabgroup("tools", &["a", "y"]),
        ],
    );
    let mut keyboard = settled(&tree);
    assert!(keyboard.select_key(None, "y"));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("y"));
    assert_eq!(
        key_of_current(&keyboard, 1).as_deref(),
        Some("a"),
        "only the first holder"
    );
    assert!(keyboard.select_key(None, "a"));
    assert_eq!(key_of_current(&keyboard, 1).as_deref(), Some("a"));
    assert_eq!(keyboard.active(), Some(0));
    assert!(!keyboard.select_key(None, "missing"));
}

/// Keys are unique only among siblings, so a `select` that names a stop's
/// key path selects there, past an earlier stop holding the same key (F19).
#[test]
fn select_key_in_a_named_stop_passes_an_earlier_holder_of_the_key() {
    let tree = div(
        Some("root"),
        vec![
            list("rows", 3, 0, &["x", "y", "z"]),
            tabgroup("tools", &["a", "y"]),
        ],
    );
    let mut keyboard = settled(&tree);
    assert!(keyboard.select_key(Some("root/tools"), "y"));
    assert_eq!(key_of_current(&keyboard, 1).as_deref(), Some("y"));
    assert_eq!(
        key_of_current(&keyboard, 0).as_deref(),
        Some("x"),
        "the list keeps its selection"
    );
    assert!(
        !keyboard.select_key(Some("root/tools"), "z"),
        "z is in the list only"
    );
    assert!(!keyboard.select_key(Some("root/missing"), "y"));
}

#[test]
fn a_named_stop_selects_a_remembered_key() {
    let tree = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 100, 40, &["r40", "r41"]),
        ],
    );
    let mut keyboard = settled(&tree);
    assert!(keyboard.select_key(Some("root/rows"), "r41"));
    assert_eq!(
        keyboard
            .selected_rows()
            .values()
            .copied()
            .collect::<Vec<_>>(),
        [41]
    );
    assert!(keyboard.select_key(Some("root/tools"), "b"));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));
    assert!(!keyboard.select_key(Some("root/rows"), "gone"));
    assert!(!keyboard.select_key(Some("elsewhere"), "b"));
}

#[test]
fn the_selected_members_are_those_of_every_group() {
    let tree = div(
        Some("root"),
        vec![tabgroup("tools", &["a", "b"]), entry("lone")],
    );
    let keyboard = settled(&tree);
    let selected = keyboard.selected_members();
    assert!(selected.contains("view/root/tools/#0/a"));
    assert!(selected.contains("view/root/lone"));
    assert_eq!(selected.len(), 2);
}

#[test]
fn the_owner_gets_the_same_maps_until_a_selection_or_a_reveal_changes() {
    let tree = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 10, 0, &["r0", "r1"]),
        ],
    );
    let mut keyboard = settled(&tree);
    let (members, rows, reveals) = (
        keyboard.selected_members(),
        keyboard.selected_rows(),
        keyboard.reveals(),
    );
    assert!(
        Rc::ptr_eq(&members, &keyboard.selected_members())
            && Rc::ptr_eq(&rows, &keyboard.selected_rows())
            && Rc::ptr_eq(&reveals, &keyboard.reveals()),
        "a frame that changes nothing shares the maps of the frame before"
    );

    assert!(keyboard.select_path("view/root/tools/#0/b"));
    assert!(
        keyboard.selected_members().contains("view/root/tools/#0/b"),
        "the pointer moved the member"
    );
    assert!(
        !Rc::ptr_eq(&members, &keyboard.selected_members()),
        "a new selection builds the maps again"
    );

    let after_the_pointer = keyboard.selected_rows();
    assert!(keyboard.select_path("view/root/rows/r1"));
    assert_eq!(keyboard.selected_rows().get("view/root/rows"), Some(&1));
    assert!(!Rc::ptr_eq(&after_the_pointer, &keyboard.selected_rows()));

    let before_a_key = keyboard.reveals();
    assert!(keyboard.select_key(None, "r0"));
    assert_ne!(
        keyboard.reveals().get("view/root/rows"),
        before_a_key.get("view/root/rows"),
        "a reveal gives the stop a new generation"
    );

    let before_a_tree = keyboard.selected_members();
    keyboard.settle(&tree, &parsed, false);
    assert!(
        !Rc::ptr_eq(&before_a_tree, &keyboard.selected_members()),
        "a new tree builds the maps again"
    );
}

#[test]
fn the_keyboard_names_what_the_search_field_scrolls_by_its_walk() {
    let scrolling_detail = |key: &str, children: Vec<Tree>| {
        let mut detail = Tree::from(DivProps {
            key: Some(key.into()),
            overflow: torchsnap_ui_kit::tokens::Overflow {
                x: torchsnap_ui_kit::tokens::OverflowMode::Visible,
                y: torchsnap_ui_kit::tokens::OverflowMode::Auto,
            },
            children,
            ..DivProps::default()
        });
        if let Primitive::Div(props) = &mut detail {
            props.scrolled_by_search_field = true;
        }
        detail
    };
    let reading = |key: &str| {
        let Primitive::VirtualList(mut props) = list(key, 1, 0, &["line"]) else {
            unreachable!("`list` builds a list");
        };
        props.reading = true;
        Primitive::VirtualList(props)
    };

    let marked = div(
        Some("root"),
        vec![
            reading("code"),
            div(
                Some("pane"),
                vec![scrolling_detail("detail", vec![text("a long text")])],
            ),
        ],
    );
    assert_eq!(
        settled(&marked).scrolled_by_search_field(),
        Some("view/root/pane/detail"),
        "the marked div wins over a list of lines before it"
    );
    let unmarked = div(
        Some("root"),
        vec![
            list("history", 1, 0, &["a"]),
            reading("code"),
            reading("more"),
        ],
    );
    assert_eq!(
        settled(&unmarked).scrolled_by_search_field(),
        Some("view/root/code"),
        "without a marked div, the first list of lines to read"
    );
    assert_eq!(
        settled(&div(None, vec![text("x")])).scrolled_by_search_field(),
        None
    );
    let mut keyboard = settled(&marked);
    keyboard.settle(&unmarked, &parsed, false);
    assert_eq!(
        keyboard.scrolled_by_search_field(),
        Some("view/root/code"),
        "a new tree replaces it"
    );
    keyboard.settle(&div(None, vec![text("x")]), &parsed, false);
    assert_eq!(keyboard.scrolled_by_search_field(), None);
}

#[test]
fn select_path_selects_a_member_or_a_row_by_its_path() {
    let tree = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 10, 2, &["r2", "r3"]),
        ],
    );
    let mut keyboard = settled(&tree);
    assert!(keyboard.select_path("view/root/tools/#0/b"));
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("b"));
    assert!(
        !keyboard.select_path("view/root/tools/#0/b"),
        "already selected"
    );
    assert!(keyboard.select_path("view/root/rows/r3"));
    assert_eq!(key_of_current(&keyboard, 1).as_deref(), Some("r3"));
    assert!(
        keyboard.select_path("view/root/rows/#7"),
        "a row the tree does not hold"
    );
    assert_eq!(
        keyboard
            .selected_rows()
            .values()
            .copied()
            .collect::<Vec<_>>(),
        [7]
    );
    assert!(!keyboard.select_path("view/root/elsewhere"));
}

// ---- behind an overlay (O13) ----------------------------------------------

/// `behind` with a dialog of two buttons over it.
fn under_a_dialog(behind: Tree) -> Tree {
    div(
        Some("root"),
        vec![
            behind,
            Tree::from(OverlayProps {
                label: line("Delete?"),
                dismiss: Some("keep".into()),
                child: tabgroup("buttons", &["keep", "delete"]),
            }),
        ],
    )
}

#[test]
fn the_selections_behind_an_overlay_stay_while_it_shows() {
    let rows: Vec<String> = (30..50).map(|n| format!("r{n}")).collect();
    let keys: Vec<&str> = rows.iter().map(String::as_str).collect();
    let behind = list("rows", 100, 30, &keys);
    let mut keyboard = settled(&div(Some("root"), vec![behind.clone()]));
    assert!(keyboard.select_key(None, "r40"));

    keyboard.settle(&under_a_dialog(behind.clone()), &parsed, false);
    assert_eq!(
        keyboard.stops().len(),
        1,
        "Tab reaches the dialog's buttons only"
    );
    assert_eq!(
        keyboard.active(),
        Some(0),
        "the dialog takes the field's keys"
    );
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("keep"));
    assert_eq!(
        keyboard.selected_rows().get("view/root/rows").copied(),
        Some(40),
        "the row behind the scrim draws selected"
    );
    assert_eq!(
        keyboard.selected_key_in("root/rows").as_deref(),
        Some("r40"),
        "an excerpt asked for meanwhile centres on it"
    );

    keyboard.settle(&div(Some("root"), vec![behind]), &parsed, false);
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("r40"));
}

#[test]
fn a_selection_behind_an_overlay_follows_its_key_into_a_new_tree() {
    let mut keyboard = settled(&div(
        Some("root"),
        vec![tabgroup("tools", &["a", "b", "c"])],
    ));
    assert!(keyboard.select_key(None, "c"));
    keyboard.settle(
        &under_a_dialog(tabgroup("tools", &["a", "b", "c"])),
        &parsed,
        false,
    );
    // The gadget dropped "a" while the dialog showed.
    keyboard.settle(
        &under_a_dialog(tabgroup("tools", &["b", "c"])),
        &parsed,
        false,
    );
    keyboard.settle(
        &div(Some("root"), vec![tabgroup("tools", &["b", "c"])]),
        &parsed,
        false,
    );
    assert_eq!(key_of_current(&keyboard, 0).as_deref(), Some("c"));
}

// ---- reveals (O1, O10, O15) -------------------------------------------------

#[test]
fn a_move_by_key_reveals_the_selection_and_the_pointer_does_not() {
    let tree = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 10, 0, &["r0", "r1", "r2"]),
        ],
    );
    let mut keyboard = settled(&tree);
    let report = row_report(&["view/root/tools/#0/a", "view/root/tools/#0/b"]);
    let reveal_of = |keyboard: &Keyboard, path: &str| keyboard.reveals().get(path).copied();
    let (rows, tools) = ("view/root/rows", "view/root/tools");
    let start = (reveal_of(&keyboard, rows), reveal_of(&keyboard, tools));
    assert!(
        start.0.is_some() && start.1.is_some(),
        "every stop has a generation: {start:?}"
    );

    assert!(keyboard.select_path("view/root/rows/r2"));
    assert!(keyboard.select_path("view/root/tools/#0/b"));
    assert_eq!(
        (reveal_of(&keyboard, rows), reveal_of(&keyboard, tools)),
        start,
        "the pointer reveals nothing"
    );

    let mut last = start.0;
    let mut revealed = |keyboard: &Keyboard, what: &str| {
        let now = reveal_of(keyboard, rows);
        assert_ne!(now, last, "{what} reveals the row");
        last = now;
    };
    assert!(keyboard.move_in(1, Arrow::Up, &report));
    revealed(&keyboard, "a step");
    assert!(keyboard.page(1, true, &report));
    revealed(&keyboard, "a page");
    assert!(keyboard.select_key(None, "r1"));
    revealed(&keyboard, "a select");
    assert!(keyboard.select_key(Some("root/rows"), "r0"));
    revealed(&keyboard, "a named select");
    keyboard.settle(&tree, &parsed, true);
    revealed(&keyboard, "a reset");
    // The rows the tree holds moved down by one, so the key finds r0 at
    // index 1.
    let moved = div(
        Some("root"),
        vec![
            tabgroup("tools", &["a", "b"]),
            list("rows", 10, 0, &["new", "r0", "r1", "r2"]),
        ],
    );
    keyboard.settle(&moved, &parsed, false);
    revealed(&keyboard, "a settle that moved the row by its key");

    keyboard.settle(&moved, &parsed, false);
    assert_eq!(
        reveal_of(&keyboard, rows),
        last,
        "a settle that keeps the row reveals nothing"
    );
    let tools_before = reveal_of(&keyboard, tools);
    assert!(keyboard.move_in(0, Arrow::Right, &report));
    assert_ne!(
        reveal_of(&keyboard, tools),
        tools_before,
        "a step in a group"
    );
    assert_eq!(reveal_of(&keyboard, rows), last, "the list's stays");
}
