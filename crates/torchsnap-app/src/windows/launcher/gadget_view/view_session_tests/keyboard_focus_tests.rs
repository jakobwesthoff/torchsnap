// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which stop has the focus and what the keys do there.

use super::super::*;
use super::support::*;
use crate::test_support::launcher::FakeLauncher;
use crate::windows::launcher::{CHANGE_DELAY, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_gadget_ui::Effect;
use torchsnap_ui_kit::primitives::{DivProps, TabgroupProps};
use torchsnap_ui_kit::text::Block;
use torchsnap_ui_kit::{Actions, Slot};

// =========================================================
// Focus and the keys that follow it
// =========================================================

/// The calculator's view under a notice with Open and Dismiss buttons.
fn calc_with_notice<'a>(
    port: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = on_fruit(port, false, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notices = vec![clipboard_notice()];
        cx.notify();
    });
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn tab_walks_the_notices_buttons_and_the_views_stops_and_comes_back_to_the_field(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    assert!(field_focused(&launcher, cx));

    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached a notice button");
    assert_eq!(focused_stop(&launcher, cx), None, "not yet the view");
    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/fruit"),
        "after the notice's two buttons, the list"
    );
    tab(cx);
    assert!(
        field_focused(&launcher, cx),
        "the walk came back to the field"
    );

    press_and_draw(cx, "shift-tab");
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/fruit"),
        "Shift+Tab reached the last stop"
    );
}

#[gpui::test]
fn tab_with_no_other_control_stays_on_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![text("Nothing to pick")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    tab(cx);
    assert!(field_focused(&launcher, cx));
    press_and_draw(cx, "shift-tab");
    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn return_on_a_focused_notice_button_runs_nothing_of_the_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    port.calls();
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));
    assert_eq!(focused_stop(&launcher, cx), None, "a notice button");

    cx.simulate_keystrokes("enter");

    assert!(
        activations(&port.calls()).is_empty(),
        "the selected row ran"
    );
}

#[gpui::test]
fn the_arrows_leave_the_selection_alone_while_a_notice_button_has_focus(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    let before = selected(&launcher, cx);
    tab(cx);

    cx.simulate_keystrokes("down down pagedown up");

    assert_eq!(selected(&launcher, cx), before);
}

#[gpui::test]
fn escape_from_a_control_of_the_card_only_takes_focus_back_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    type_query(&launcher, "=12", cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    cx.simulate_keystrokes("escape");

    assert!(field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=12", "the query stayed");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

#[gpui::test]
fn the_escape_labels_say_back_to_search_while_a_control_of_the_card_has_focus(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    type_query(&launcher, "=12", cx);
    let escape_hint = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.update_in(cx, |launcher, window, cx| {
            let in_content = launcher.content_focused(window, cx);
            launcher.escape_hint(in_content, None, cx)
        })
    };
    assert_eq!(escape_hint(&launcher, cx), "Clear");

    tab(cx);
    assert_eq!(escape_hint(&launcher, cx), "Back to search");

    cx.simulate_keystrokes("escape");
    assert_eq!(escape_hint(&launcher, cx), "Clear");
}

#[gpui::test]
fn a_focused_button_that_leaves_the_card_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    launcher.update(cx, |launcher, cx| {
        launcher.notices.clear();
        cx.notify();
    });
    cx.run_until_parked();

    assert!(field_focused(&launcher, cx));
    let before = selected(&launcher, cx);
    cx.simulate_keystrokes("down");
    assert_ne!(selected(&launcher, cx), before, "the arrows work again");
}

#[gpui::test]
fn return_and_space_press_the_focused_buttons_of_the_confirmation(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));

    // Focus opens on the action; Cancel is one Tab away.
    tab(cx);
    assert!(cancel_focused(&launcher, cx), "Tab reached Cancel");
    press_and_release(cx, "enter");
    assert!(!waiting(&launcher, cx), "Return pressed Cancel");
    assert!(activations(&port.calls()).is_empty(), "Return confirmed");

    press(cx, "cmd-backspace");
    press_and_release(cx, "space");
    assert_eq!(
        activations(&port.calls()).len(),
        1,
        "Space pressed the action's button"
    );
}

#[gpui::test]
fn the_delete_key_with_a_control_of_the_card_focused_asks_and_return_confirms(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notices = vec![clipboard_notice()];
        cx.notify();
    });
    cx.run_until_parked();
    tab(cx);
    assert!(in_content(&launcher, cx));

    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));
    assert!(
        action_focused(&launcher, cx),
        "the confirmation took focus to its action"
    );

    press_and_release(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
    assert!(field_focused(&launcher, cx), "focus went to the field");
}

#[gpui::test]
fn a_click_on_a_view_row_leaves_the_arrows_to_the_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    let apple = cx.debug_bounds("apple").expect("the row is drawn");
    cx.simulate_click(apple.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn tab_then_return_in_one_frame_runs_no_row(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    // Tab to the second link and Return, before any frame is drawn
    // between them.
    tab(cx);
    cx.simulate_keystrokes("tab enter");
    assert!(in_content(&launcher, cx));
    assert!(
        activations(&port.calls()).is_empty(),
        "Return ran the selected row"
    );
}

#[gpui::test]
fn a_views_scroll_area_is_a_stop_of_tab(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let lines = (0..80).map(|line| text(&format!("line {line}"))).collect();
    let scroll = Tree::from(DivProps {
        key: Some("log".into()),
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Auto,
        },
        children: lines,
        ..DivProps::default()
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![scroll]))), None, None, 0),
    );
    settle(cx);

    tab(cx);

    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/log"),
        "Tab did not reach the scroll area"
    );
    assert!(in_content(&launcher, cx));
}

/// Wrapped code is as tall as its lines, so the `div` that scrolls it is
/// the stop; unwrapped code is a list of its lines and a stop itself.
#[gpui::test]
fn a_views_code_is_a_stop_of_tab(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::{Code, code};

    let lines = (0..200)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![
                scrolling_pane(
                    "log",
                    code(Code {
                        wrap: true,
                        ..Code::new("wrapped", Block::sanitized(&lines))
                    }),
                ),
                pane(code(Code::new("lines", Block::sanitized(&lines)))),
            ]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/log"),
        "the `div` around wrapped code scrolls it"
    );
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/lines"),
        "unwrapped code is a list of its lines"
    );
}

// =========================================================
// Stops, the focus and the pointer
// =========================================================

/// `child` in a pane keyed `key` that scrolls it upright.
fn scrolling_pane(key: &str, child: Tree) -> Tree {
    let Tree::Div(mut pane) = pane(child) else {
        unreachable!("a pane is a div");
    };
    pane.key = Some(key.into());
    pane.overflow.y = torchsnap_ui_kit::tokens::OverflowMode::Auto;
    Tree::Div(pane)
}

/// A tabgroup keyed `tools` of the buttons `a` and `b` side by side,
/// above a list keyed `rows` of `r0` to `r2`; every actionable runs
/// `run <key>`.
fn tools_view() -> Arc<ViewTree> {
    let tools = Tree::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: Tree::from(DivProps {
            children: vec![tool("a"), tool("b")],
            ..DivProps::default()
        }),
    });
    let rows = ["r0", "r1", "r2"]
        .iter()
        .map(|key| {
            row(
                key,
                key,
                Actions::new().primary("Run", format!("run {key}")),
            )
        })
        .collect();
    checked(column(vec![tools, pane(rows_list("rows", rows))]))
}

/// The renderer's path of the tabgroup of [`tools_view`].
const TOOLS: &str = "view:1/#0/tools";

/// The renderer's path of the list of [`tools_view`].
const ROWS: &str = "view:1/#0/#1/rows";

/// A launcher on `=` showing [`tools_view`], laid out and past any dwell.
fn on_tools<'a>(
    port: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tools_view()), None, None, 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn tab_goes_from_the_field_to_a_tabgroup_then_a_list_and_escape_comes_back(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    assert!(field_focused(&launcher, cx));

    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(TOOLS));
    assert!(in_content(&launcher, cx));
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some(ROWS),
        "a list is one stop after the group"
    );

    escape(cx);
    assert!(
        field_focused(&launcher, cx),
        "Escape took focus to the field"
    );
    assert_eq!(field(&launcher, cx), "=", "and left the query");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

#[gpui::test]
fn the_arrows_move_the_focused_stops_selection_and_leave_the_active_stops(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);
    tab(cx);

    press(cx, "down down");

    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("a"),
        "the tabgroup takes the field's keys and stayed"
    );

    // From the field the arrows go to the active stop, the group.
    escape(cx);
    press(cx, "right");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("b"));
    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
}

#[gpui::test]
fn return_on_a_focused_stop_runs_its_selected_actionable(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_tools(&port, cx);
    tab(cx);
    tab(cx);
    press(cx, "down enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/rows/r1".to_owned(), Slot::Primary)],
        "the focused list's row ran"
    );

    escape(cx);
    press(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/tools/#0/a".to_owned(), Slot::Primary)],
        "from the field, the active stop's member"
    );
}

#[gpui::test]
fn a_click_on_a_row_selects_it_and_runs_its_primary(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    let r2 = cx.debug_bounds("r2").expect("the row is drawn");

    cx.simulate_click(r2.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/rows/r2".to_owned(), Slot::Primary)]
    );
    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
}

#[gpui::test]
fn the_pointer_selects_the_group_member_it_moves_over(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("a"));
    let b = cx.debug_bounds("b").expect("the button is drawn");

    cx.simulate_mouse_move(b.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("b"));
    assert!(
        activations(&port.calls()).is_empty(),
        "pointing runs nothing"
    );
}

#[gpui::test]
fn a_select_selects_in_the_first_stop_that_holds_the_key_and_leaves_the_active_stop(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    let active = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.keyboard.active())
    });

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::Select("r2".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
    assert_eq!(selected(&launcher, cx).as_deref(), Some("a"));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.keyboard.active())
        }),
        active,
        "the active stop stays the group"
    );
}

// =========================================================
// A letter typed on a stop goes to the search field
// =========================================================

#[gpui::test]
fn a_letter_typed_while_a_stop_has_focus_goes_to_the_search_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(TOOLS));

    cx.simulate_keystrokes("x");

    assert!(
        field_focused(&launcher, cx),
        "the letter did not take focus back"
    );
    assert_eq!(field(&launcher, cx), "=x");
}

#[gpui::test]
fn a_letter_typed_while_a_link_has_focus_goes_to_the_search_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached a link");

    cx.simulate_keystrokes("x");

    assert!(field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=x");
}

#[gpui::test]
fn a_shortcut_or_a_space_typed_on_a_stop_stays_off_the_search_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);

    cx.simulate_keystrokes("ctrl-x space");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn a_letter_typed_on_the_buttons_of_a_views_overlay_stays_off_the_search_field(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    tab(cx);
    assert!(
        focused_stop(&launcher, cx).is_some(),
        "a dialog button has focus"
    );

    cx.simulate_keystrokes("x");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn a_letter_typed_on_a_control_of_the_card_other_than_a_stop_stays_there(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx), "a confirmation button has focus");

    cx.simulate_keystrokes("x");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}
