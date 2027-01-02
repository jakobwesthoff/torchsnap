// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running a view's actions, and the dwell that holds them back.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::gadget_view::stack::OpenOrigin;
use crate::windows::launcher::{CHANGE_DELAY, CHANGED_NOTICE, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::time::Duration;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::{Actions, Primitive, Slot};

// =========================================================
// The selection and its rest
// =========================================================

/// The UI tree path of the row keyed `key` of the fruit list.
fn fruit_row(key: &str) -> String {
    format!("/fruit/{key}")
}

// =========================================================
// Running a view's actions and the dwell
// =========================================================

#[gpui::test]
fn the_launcher_reports_each_tree_it_paints_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("4", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    port.deliver(1, view_update(1, 1, None, Vec::new(), Origin::Launcher));
    cx.run_until_parked();
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    settle(cx);

    let painted: Vec<u64> = port
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Painted(_, version) => Some(version),
            _ => None,
        })
        .collect();
    assert_eq!(painted, [1, 2]);
}

#[gpui::test]
fn enter_runs_the_selected_actionables_primary_of_the_painted_tree(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);

    press(cx, "enter");
    press(cx, "down enter");

    assert_eq!(
        activations(&port.calls()),
        [
            (1, fruit_row("result"), Slot::Primary),
            (1, fruit_row("apple"), Slot::Primary),
        ]
    );
}

#[gpui::test]
fn a_slot_key_runs_the_actionables_slot_and_falls_through_when_it_lacks_it(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);

    press(cx, "down down cmd-backspace");
    assert_eq!(
        activations(&port.calls()),
        [(1, fruit_row("cherry"), Slot::Delete)]
    );
    assert_eq!(field(&launcher, cx), "=", "the key did not reach the field");

    type_query(&launcher, "=2", cx);
    port.calls();
    // The result row fills no delete slot: the key deletes the field's
    // text.
    press(cx, "cmd-backspace");
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(field(&launcher, cx), "");
}

/// A list keyed `fruit` the gadget filters itself, each row pasting its
/// fruit.
fn picked_list(fruit: &[&str]) -> Arc<ViewTree> {
    checked(rows_list(
        "fruit",
        fruit
            .iter()
            .map(|name| {
                row(
                    name,
                    name,
                    Actions::new().primary("Paste", format!("paste {name}")),
                )
            })
            .collect(),
    ))
}

/// The `=` view showing `first` with the selection moved to `moved_to`,
/// then the user typing `2`, answered by `answer`.
fn typed_over<'a>(
    first: Arc<ViewTree>,
    moved_to: &str,
    answer: Arc<ViewTree>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(first), None, None, 0));
    cx.run_until_parked();
    while selected(&launcher, cx).is_some_and(|key| key != moved_to) {
        press(cx, "down");
    }
    type_query(&launcher, "=2", cx);
    let covered = port.views.last_seq();
    port.deliver(1, update(1, 2, Some(answer), None, None, covered));
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn the_tree_answering_a_new_query_selects_its_first_row_over_the_old_key(cx: &mut TestAppContext) {
    let (launcher, cx) = typed_over(
        picked_list(&["apple", "banana", "cherry"]),
        "cherry",
        picked_list(&["banana", "cherry"]),
        cx,
    );

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn the_tree_answering_a_new_query_after_an_empty_one_selects_its_first_row(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = typed_over(
        picked_list(&[]),
        "",
        picked_list(&["apple", "banana", "cherry"]),
        cx,
    );

    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
}

#[gpui::test]
fn a_move_before_the_answer_keeps_the_users_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    press(cx, "down");
    let covered = port.views.last_seq();

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["avocado", "banana", "cherry"])),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn the_pointer_before_the_answer_keeps_the_pointed_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(1),
            "view:1/fruit/banana",
            gpui::Point::default(),
            None,
            cx,
        );
    });
    let covered = port.views.last_seq();

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["avocado", "banana", "cherry"])),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_tree_that_answers_an_older_query_leaves_the_reset_to_the_newest(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    let older = port.views.last_seq();
    type_query(&launcher, "=23", cx);
    let newest = port.views.last_seq();

    // A reset would select kiwi; the tree keeps the key instead.
    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["kiwi", "apple", "banana"])),
            None,
            None,
            older,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));

    port.deliver(
        1,
        update(
            1,
            3,
            Some(picked_list(&["lime", "apple"])),
            None,
            None,
            newest,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("lime"));
}

#[gpui::test]
fn a_click_on_an_actionable_selects_it_and_runs_its_primary(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let before = latest(&launcher, cx);

    click(&launcher, (1, 1), "view:1/fruit/cherry", cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(
        activations(&port.calls()),
        [(1, fruit_row("cherry"), Slot::Primary)]
    );
    assert!(
        latest(&launcher, cx) > before,
        "the click is an interaction"
    );
}

#[gpui::test]
fn a_click_on_an_unselected_actionable_runs_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    port.views.take_activation_stamps();

    click(&launcher, (1, 1), "view:1/fruit/cherry", cx);

    let latest = latest(&launcher, cx);
    assert_eq!(port.views.take_activation_stamps(), [latest]);
}

#[gpui::test]
fn a_resting_selection_reaches_the_view_before_the_action(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DELAY);
    port.calls();

    press(cx, "down enter");

    let calls = port.calls();
    let selected_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Send(_, ViewInput::Selected(Some(told))) if told.key == "apple"))
        .expect("the selection went out");
    let activated_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Activate { .. }))
        .expect("the action ran");
    assert!(selected_at < activated_at, "{calls:?}");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(
        !port
            .calls()
            .iter()
            .any(|call| matches!(call, ViewCall::Send(..))),
        "the rest sends nothing more"
    );
}

#[gpui::test]
fn a_changed_actionable_holds_enter_for_the_dwell_then_runs(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(1));
    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

/// The update of a call whose only event was the completion of a task's
/// request: it carries the stamp the request inherited, is the user's change
/// while it carries one and the gadget's own without, and reports no launcher
/// event as covered.
fn completion_update(
    session: u64,
    version: u64,
    tree: Arc<ViewTree>,
    effects: Vec<torchsnap_gadget_ui::Effect>,
    stamp: Option<UserStamp>,
) -> ViewMessage {
    let origin = stamp.map_or(Origin::Gadget, Origin::User);
    view_update(session, version, Some(tree), effects, origin)
}

#[gpui::test]
fn a_stamped_completion_that_changes_the_selected_row_is_the_users_change_and_holds_no_enter(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let inherited = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        completion_update(
            1,
            2,
            fruit_view("5", &["apple"]),
            Vec::new(),
            Some(inherited),
        ),
    );
    cx.run_until_parked();
    port.calls();

    // The completion carries the stamp of the user's input, so its tree
    // is the user's change and Enter is not held.
    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1, "no dwell holds Enter");
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        None
    );
}

#[gpui::test]
fn an_unstamped_completion_update_answers_no_input_so_its_select_is_dropped_and_its_tree_takes_the_dwell(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let before = selected(&launcher, cx);

    // A sleep's completion carries no stamp, so its select is the host's
    // doing and its tree is not an answer to the user.
    port.deliver(
        1,
        completion_update(
            1,
            2,
            fruit_view("5", &["apple", "cherry"]),
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            None,
        ),
    );
    cx.run_until_parked();
    port.calls();

    assert_eq!(selected(&launcher, cx), before, "the select was dropped");
    press(cx, "enter");
    assert!(
        activations(&port.calls()).is_empty(),
        "the changed row holds Enter for the dwell"
    );
}

#[gpui::test]
fn a_changed_actionable_holds_enter_through_a_later_tree_that_leaves_it_as_it_is(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    // The row the selection rests on reads as in the tree before.
    port.deliver(
        1,
        view_update(
            1,
            3,
            Some(fruit_view("5", &["apple", "banana"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(101));
    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty(), "held");
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn another_item_under_an_unmoved_selection_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "banana", "cherry"], cx);
    press(cx, "down down");
    cx.executor().advance_clock(CHANGE_DELAY);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("4", &["apple", "cherry"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty(), "held");

    // A move of the user's own lifts it.
    press(cx, "up enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_select_answering_the_users_move_runs_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_tree_answering_the_users_move_that_changes_the_actionable_runs_at_once(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_tree_of_a_tick_beside_the_users_move_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Mixed(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_of_a_call_with_the_gadgets_own_events_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::Mixed(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_in_the_tree_that_answered_the_typing_runs_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    type_query(&launcher, "=c", cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple", "cherry"])),
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(2, fruit_row("cherry"), Slot::Primary)]
    );
}

#[gpui::test]
fn the_tree_answering_a_set_query_echo_takes_the_dwell(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::SetQuery("1".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("1", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn enter_right_after_the_first_tree_of_a_typed_view_runs(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=1+1", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("2", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(50));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn enter_after_a_rebuild_lost_the_remembered_item_is_held(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("4", &["apple", "banana"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    press(cx, "down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);
    port.deliver(
        3,
        view_update(
            3,
            1,
            Some(fruit_view("4", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

// =========================================================
// Disabled actionables
// =========================================================

#[gpui::test]
fn return_and_a_slot_key_on_a_disabled_row_run_nothing(cx: &mut TestAppContext) {
    let mut off = opening_row("off", true);
    if let Primitive::Actionable(props) = &mut off {
        props.disabled = true;
    }
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let tree = checked(rows_list("notes", vec![off, opening_row("on", true)]));
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("off"),
        "the arrows walk the rows by index, the disabled one too"
    );
    let footer = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .map(|open| open.footer_state(None, gpui::OperatingSystem::Mac))
            .expect("a view")
    });
    assert!(footer.primary.is_none(), "the footer offers nothing to run");
    assert!(
        !context_has(cx, slots::slot_context_key(Slot::Delete)),
        "Cmd+Backspace stays with the field"
    );

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
    press(cx, "down enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/notes/on".to_owned(), Slot::Primary)]
    );

    // The key goes on to the field, which deletes the prefix.
    press(cx, "up cmd-backspace");
    assert!(activations(&port.calls()).is_empty());
}

// =========================================================
// Held keys
// =========================================================

/// The press runs the selected row's action once; its repeats run nothing.
#[gpui::test]
fn a_held_return_runs_the_selected_actionable_once(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_trash(&port, cx);

    press(cx, "enter");
    repeat_and_release(cx, "enter", 3);

    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Primary)]
    );

    press_and_release(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Primary)],
        "the next press runs it again"
    );
}

/// With confirmations off, a held Cmd+Backspace deleted book after book.
#[gpui::test]
fn with_confirmations_off_a_held_cmd_backspace_deletes_one_book(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    set_confirm_destructive(&launcher, false, cx);

    press(cx, "cmd-backspace");
    repeat_and_release(cx, "cmd-backspace", 3);

    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)]
    );
    assert!(!waiting(&launcher, cx));

    press_and_release(cx, "cmd-backspace");
    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)],
        "the next press deletes again"
    );
}
