// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scrolling from the field, scroll bars and kept offsets.

use super::support::*;
use crate::test_support::launcher::FakeLauncher;
use crate::windows::launcher::Launcher;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::components::{
    List, ListWithDetail, list_with_detail, scroll_area, whole_view_area,
};
use torchsnap_ui_kit::primitives::DivProps;
use torchsnap_ui_kit::text::Line;

/// Unwrapped code of `lines` lines keyed `code`.
fn unwrapped_code(lines: usize) -> Tree {
    let source: String = (0..lines)
        .map(|line| format!("let line_{line} = {line};"))
        .collect::<Vec<_>>()
        .join("\n");
    torchsnap_ui_kit::components::code(torchsnap_ui_kit::components::Code::new(
        "code",
        torchsnap_ui_kit::text::Block::sanitized(&source),
    ))
}

/// The launcher on `=` with `tree` as its first tree, laid out.
fn on_tree(
    tree: Tree,
    cx: &mut TestAppContext,
) -> (Arc<FakeLauncher>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(checked(tree)), None, None, 0));
    settle(cx);
    settle(cx);
    (port, launcher, cx)
}

/// Unwrapped code of `lines` lines in a pane `height` points high.
fn code_in_pane(lines: usize, height: f32) -> Tree {
    pane_of(unwrapped_code(lines), height)
}

/// Unwrapped code of `lines` lines of 400 characters, wider than the
/// launcher, in a pane `height` points high.
fn wide_code_in_pane(lines: usize, height: f32) -> Tree {
    let source = vec!["x".repeat(400); lines].join("\n");
    let code = torchsnap_ui_kit::components::code(torchsnap_ui_kit::components::Code::new(
        "code",
        torchsnap_ui_kit::text::Block::sanitized(&source),
    ));
    pane_of(code, height)
}

fn pane_of(code: Tree, height: f32) -> Tree {
    let mut pane = DivProps {
        key: Some("pane".into()),
        children: vec![code],
        ..DivProps::default()
    };
    pane.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    pane.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    pane.sizing.size.height = torchsnap_ui_kit::Size::Points(height);
    pane.sizing.shrink = 0.0;
    Tree::from(pane)
}

/// Draws frames until the detail's pane keeps its height for two rounds
/// of them, and returns that height. A bar's strip is decided from the
/// last layout, so the pane has its final height a few frames after the
/// tree arrived, and how many frames that takes is not what a test is
/// about.
fn settled_detail_viewport(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    let mut last = detail_viewport(launcher, cx);
    for _ in 0..10 {
        settle(cx);
        let now = detail_viewport(launcher, cx);
        if now == last {
            return now;
        }
        last = now;
    }
    panic!("the pane's height keeps changing, now {last}");
}

/// Presses `keys` one by one and returns how far the detail is scrolled
/// after each.
fn scrolled_after(
    keys: &[&'static str],
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> Vec<(&'static str, f32)> {
    let mut moves = Vec::new();
    for &key in keys {
        press(cx, key);
        settle(cx);
        settle(cx);
        moves.push((key, detail_scrolled(launcher, cx)));
    }
    moves
}

// =========================================================
// Ctrl+D and Ctrl+U scroll a long detail from the field
// =========================================================

/// How far the detail that scrolls from the field is scrolled.
fn detail_scrolled(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        let path = open
            .keyboard
            .keyboard
            .scrolled_by_search_field()
            .expect("the detail scrolls from the field");
        open.keyboard
            .report
            .scroll_handle(path)
            .map_or(0.0, |handle| {
                torchsnap_ui::scroll::handle_steps::scrolled(&handle)
            })
    })
}

/// How high the pane of the detail that scrolls from the field is.
fn detail_viewport(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        let path = open
            .keyboard
            .keyboard
            .scrolled_by_search_field()
            .expect("the detail scrolls from the field");
        open.keyboard
            .report
            .scroll_handle(path)
            .map_or(0.0, |handle| f32::from(handle.bounds().size.height))
    })
}

#[gpui::test]
fn long_wrapped_code_in_the_detail_lets_the_detail_scroll_from_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let source: String = (0..80)
        .map(|line| format!("line {line} of the copied text\n"))
        .collect();
    let tree = notes_with_detail(
        scroll_area(
            "detail",
            vec![torchsnap_ui_kit::components::code(
                torchsnap_ui_kit::components::Code {
                    wrap: true,
                    ..torchsnap_ui_kit::components::Code::new(
                        "text",
                        torchsnap_ui_kit::text::Block::sanitized(&source),
                    )
                },
            )],
        )
        .scrolled_by_search_field(),
    );
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    settle(cx);
    assert!(
        has_scroll_hint(&launcher, cx),
        "the detail overflows, so Ctrl+D/U scroll it"
    );
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_an_overflowing_detail_from_the_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    assert!(field_focused(&launcher, cx));
    let text = field(&launcher, cx);

    press(cx, "ctrl-d");
    settle(cx);
    let down = detail_scrolled(&launcher, cx);
    assert_eq!(
        down,
        detail_viewport(&launcher, cx) / 2.0,
        "Ctrl+D scrolled the detail, which has no rows, by half its height"
    );

    press(cx, "ctrl-u");
    settle(cx);
    assert_eq!(
        detail_scrolled(&launcher, cx),
        0.0,
        "Ctrl+U scrolled it back"
    );
    assert_eq!(field(&launcher, cx), text, "Ctrl+U deleted in the field");
}

#[gpui::test]
fn ctrl_u_deletes_in_the_field_when_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(1, cx);
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query("=ab", window, cx)
    });
    cx.run_until_parked();

    press(cx, "ctrl-u");

    assert_eq!(field(&launcher, cx), "", "the field deleted to its start");
}

#[gpui::test]
fn the_footer_names_ctrl_d_and_ctrl_u_while_the_detail_overflows(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    assert!(has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn the_footer_leaves_ctrl_d_and_ctrl_u_out_while_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(1, cx);
    assert!(!has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn the_detail_pane_is_a_stop_of_tab(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/detail"),
        "the second Tab reached the detail, after the list"
    );
    assert!(in_content(&launcher, cx));
}

#[gpui::test]
fn the_arrows_and_page_keys_scroll_a_focused_detail_pane(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    tab(cx);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.current(None))
    });

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(
        detail_scrolled(&launcher, cx),
        torchsnap_ui::scroll::handle_steps::LINE_STEP
    );
    cx.simulate_keystrokes("pagedown");
    cx.run_until_parked();
    assert!(detail_scrolled(&launcher, cx) > 2.0 * torchsnap_ui::scroll::handle_steps::LINE_STEP);
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.current(None))
        }),
        selected,
        "the arrows scroll the pane and leave the list's selection"
    );
}

#[gpui::test]
fn tab_then_down_in_one_frame_scrolls_the_detail_and_leaves_the_list(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.current(None))
    });

    // No frame is drawn between the two keys.
    cx.simulate_keystrokes("tab down");

    assert_eq!(
        detail_scrolled(&launcher, cx),
        torchsnap_ui::scroll::handle_steps::LINE_STEP
    );
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.current(None))
        }),
        selected,
        "Down moved the list"
    );
}

#[gpui::test]
fn ctrl_d_scrolls_a_long_detail_in_its_first_frame(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(detail_of_lines(60)), None, None, 0));
    cx.run_until_parked();

    press(cx, "ctrl-d");
    cx.update(|window, cx| window.simulate_next_frame(cx));

    assert!(detail_scrolled(&launcher, cx) > 0.0);
}

// =========================================================
// The bars of a view in the launcher
// =========================================================

fn view_thumb(cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
}

/// Delivers frames until the bars have seen the layout.
fn settle_bars(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        settle(cx);
    }
}

#[gpui::test]
fn a_list_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let fruit: Vec<String> = (0..60).map(|n| format!("f{n}")).collect();
    let fruit: Vec<&str> = fruit.iter().map(String::as_str).collect();
    port.deliver(1, tree_update(1, 1, calc_tree(&fruit, false), 0));
    settle_bars(cx);
    assert!(view_thumb(cx).is_none());
}

#[gpui::test]
fn a_grid_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let port = calc();
    let (_, cx, _) = on_grid(&port, 400, cx);
    settle_bars(cx);
    assert!(view_thumb(cx).is_none());
}

/// Whether a launcher on `=` showing a `div` keyed `log` of 80 lines that
/// scrolls upright with `mode` has a bar at rest.
fn log_shows_a_bar(mode: torchsnap_ui_kit::tokens::OverflowMode, cx: &mut TestAppContext) -> bool {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let lines = (0..80).map(|line| text(&format!("line {line}"))).collect();
    let mut scroll = DivProps {
        key: Some("log".into()),
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: mode,
        },
        children: lines,
        ..DivProps::default()
    };
    scroll.sizing.size.height = torchsnap_ui_kit::Size::Points(100.0);
    scroll.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    scroll.sizing.shrink = 0.0;
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![Tree::from(scroll)]))),
            None,
            None,
            0,
        ),
    );
    settle_bars(cx);
    let scrolls = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().is_some_and(|open| {
            open.keyboard
                .report
                .scroll_handle("view:1/#0/log")
                .is_some()
        })
    });
    assert!(scrolls, "the log scrolls");
    view_thumb(cx).is_some()
}

#[gpui::test]
fn a_scrolling_div_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    assert!(!log_shows_a_bar(
        torchsnap_ui_kit::tokens::OverflowMode::Auto,
        cx
    ));
}

#[gpui::test]
fn a_div_of_overflow_scroll_in_the_launcher_keeps_its_bar(cx: &mut TestAppContext) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    assert!(log_shows_a_bar(
        torchsnap_ui_kit::tokens::OverflowMode::Scroll,
        cx
    ));
}

// =========================================================
// Kept scroll offsets
// =========================================================

#[gpui::test]
fn the_detail_of_another_item_starts_at_its_top(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_list_with_detail(60, cx);
    press(cx, "ctrl-d");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "Ctrl+D scrolled the detail"
    );

    // The gadget keys each item's detail by the item.
    let tree = notes_with_detail(
        scroll_area(
            "note 1",
            (0..60).map(|line| text(&format!("b {line}"))).collect(),
        )
        .scrolled_by_search_field(),
    );
    port.deliver(1, update(1, 2, Some(tree), None, None, 0));
    settle(cx);

    assert_eq!(detail_scrolled(&launcher, cx), 0.0);
}

#[gpui::test]
fn another_session_of_the_same_view_starts_at_the_top_of_its_detail(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_list_with_detail(60, cx);
    press(cx, "ctrl-d");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "Ctrl+D scrolled the detail"
    );

    // The view closes and opens again as a session of its own.
    type_query(&launcher, "", cx);
    type_query(&launcher, "=", cx);
    port.deliver(2, update(2, 1, Some(detail_of_lines(60)), None, None, 0));
    settle(cx);

    assert_eq!(
        detail_scrolled(&launcher, cx),
        0.0,
        "the new session starts at the top"
    );
}

#[gpui::test]
fn a_scroll_node_keeps_its_offset_when_a_sibling_without_a_key_appears(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    // A log keyed `log` that scrolls from the field, under `before` lines
    // of text without a key.
    let view = |before: usize| {
        let mut log = DivProps {
            key: Some("log".into()),
            overflow: Overflow {
                x: OverflowMode::Hidden,
                y: OverflowMode::Auto,
            },
            scrolled_by_search_field: true,
            children: (0..80).map(|line| text(&format!("line {line}"))).collect(),
            ..DivProps::default()
        };
        log.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
        log.sizing.grow = 1.0;
        log.sizing.min.height = torchsnap_ui_kit::Size::Points(0.0);
        let mut children: Vec<Tree> = (0..before).map(|_| text("Today")).collect();
        children.push(Tree::from(log));
        checked(column(children))
    };
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(view(0)), None, None, 0));
    settle(cx);
    press(cx, "ctrl-d");
    settle(cx);
    let scrolled = detail_scrolled(&launcher, cx);
    assert!(scrolled > 0.0, "Ctrl+D scrolled the log");

    port.deliver(1, update(1, 2, Some(view(1)), None, None, 0));
    settle(cx);

    assert_eq!(detail_scrolled(&launcher, cx), scrolled);
}

// =========================================================
// Unwrapped code
// =========================================================

#[gpui::test]
fn unwrapped_code_alone_takes_none_of_the_fields_keys(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(80)]), cx);
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        assert_eq!(open.keyboard.keyboard.active(), None);
        assert!(open.keyboard.current(None).is_none(), "nothing is selected");
    });
}

#[gpui::test]
fn unwrapped_code_above_a_list_leaves_the_fields_arrows_to_the_list(cx: &mut TestAppContext) {
    let notes = rows_list(
        "notes",
        ["milk", "eggs"]
            .iter()
            .map(|note| row(note, note, Actions::new()))
            .collect(),
    );
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(3), notes]), cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("milk"));
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("eggs"));
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_unwrapped_code_from_the_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(80)]), cx);
    assert!(
        has_scroll_hint(&launcher, cx),
        "the code is taller than the view"
    );

    press(cx, "ctrl-d");
    settle(cx);
    let down = detail_scrolled(&launcher, cx);
    assert!(down > 0.0, "Ctrl+D scrolled the code");
    press(cx, "ctrl-u");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) < down,
        "Ctrl+U scrolled it back"
    );
}

/// Ctrl+D and Ctrl+U move a list of lines to read by half its height in
/// points, not by rows: a pane of 110 points moves by 55, which is no
/// multiple of the 20 point lines.
#[gpui::test]
fn ctrl_d_and_ctrl_u_move_unwrapped_code_by_half_its_height(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![code_in_pane(80, 110.0)]), cx);
    assert_eq!(settled_detail_viewport(&launcher, cx), 110.0);

    let moves = scrolled_after(&["ctrl-d", "ctrl-d", "ctrl-u", "ctrl-u"], &launcher, cx);
    assert_eq!(
        moves,
        [
            ("ctrl-d", 55.0),
            ("ctrl-d", 110.0),
            ("ctrl-u", 55.0),
            ("ctrl-u", 0.0),
        ],
    );
}

/// A view in the launcher shows its bars on hover only, so code wider than
/// the pane gets no strip for a horizontal bar, whatever the system shows,
/// and the step is half the pane.
#[gpui::test]
fn ctrl_d_and_ctrl_u_move_unwrapped_code_by_half_the_pane_whatever_the_system_shows(
    cx: &mut TestAppContext,
) {
    for hides in [false, true] {
        let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(hides);
        let (_port, launcher, cx) = on_tree(column(vec![wide_code_in_pane(80, 110.0)]), cx);
        assert_eq!(
            settled_detail_viewport(&launcher, cx),
            110.0,
            "system hiding {hides}"
        );

        let moves = scrolled_after(&["ctrl-d", "ctrl-d", "ctrl-u", "ctrl-u"], &launcher, cx);
        assert_eq!(
            moves,
            [
                ("ctrl-d", 55.0),
                ("ctrl-d", 110.0),
                ("ctrl-u", 55.0),
                ("ctrl-u", 0.0),
            ],
            "system hiding {hides}"
        );
    }
}

/// A pane lower than a line still moves, by half its height.
#[gpui::test]
fn ctrl_d_moves_unwrapped_code_in_a_low_pane_by_half_its_height(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![code_in_pane(80, 30.0)]), cx);
    assert_eq!(settled_detail_viewport(&launcher, cx), 30.0);

    let moves = scrolled_after(&["ctrl-d"], &launcher, cx);
    assert_eq!(moves, [("ctrl-d", 15.0)]);
}

// =========================================================
// A list with detail in a view that takes the whole area
// =========================================================

/// The launcher on `rows` notes beside a detail of `lines` lines, in a view
/// that takes the whole area, laid out.
fn on_whole_area_list_with_detail(
    rows: usize,
    lines: usize,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    let notes: Vec<Tree> = (0..rows)
        .map(|note| {
            let key = format!("note {note}");
            row(&key, &key, Actions::new())
        })
        .collect();
    let detail = scroll_area(
        "detail",
        (0..lines)
            .map(|line| text(&format!("line {line}")))
            .collect(),
    )
    .scrolled_by_search_field();
    let view = whole_view_area(list_with_detail(ListWithDetail::new(
        List::new("notes", Line::sanitized("notes"), notes),
        Some(detail),
    )));
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(checked(view)), None, None, 0));
    settle(cx);
    settle(cx);
    (launcher, cx)
}

/// The height of the list's viewport, how far the list can scroll and how
/// far it has.
fn list_scroll(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> (f32, f32, f32) {
    launcher.read_with(cx, |launcher, _| {
        let handle = launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.report.scroll_handle("view:1/#0/#0/#0/notes"))
            .expect("the list scrolls");
        (
            f32::from(handle.bounds().size.height),
            f32::from(handle.max_offset().y),
            -f32::from(handle.offset().y),
        )
    })
}

#[gpui::test]
fn a_short_list_with_detail_fills_the_whole_view_area(cx: &mut TestAppContext) {
    let (launcher, cx) = on_whole_area_list_with_detail(2, 2, cx);

    assert_eq!(area_height(cx), FULL_AREA);
    assert_eq!(list_scroll(&launcher, cx), (FULL_AREA, 0.0, 0.0));
    assert_eq!(detail_viewport(&launcher, cx), FULL_AREA);
}

#[gpui::test]
fn a_long_list_with_detail_scrolls_inside_the_whole_view_area(cx: &mut TestAppContext) {
    let (launcher, cx) = on_whole_area_list_with_detail(60, 60, cx);
    assert_eq!(area_height(cx), FULL_AREA);
    let (viewport, scrolls_by, _) = list_scroll(&launcher, cx);
    assert_eq!(viewport, FULL_AREA);
    assert!(scrolls_by > 0.0);
    assert_eq!(detail_viewport(&launcher, cx), FULL_AREA);

    for _ in 0..40 {
        press(cx, "down");
    }
    settle(cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("note 40"));
    assert!(list_scroll(&launcher, cx).2 > 0.0, "the list follows");

    press(cx, "ctrl-d");
    settle(cx);
    assert_eq!(detail_scrolled(&launcher, cx), FULL_AREA / 2.0);
    press(cx, "ctrl-u");
    settle(cx);
    assert_eq!(detail_scrolled(&launcher, cx), 0.0);
}
