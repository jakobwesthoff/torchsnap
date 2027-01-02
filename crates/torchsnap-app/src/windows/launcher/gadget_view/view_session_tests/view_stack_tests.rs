// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Escape and the way back through the stack of views.

use super::super::*;
use super::support::*;
use crate::ports::launcher::{EndReason, SessionId, UpdateEntry, ViewRequest};
use crate::test_support::ids::gid;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::Launcher;
use crate::windows::launcher::escape::{Activation, EscapeOutcome};
use crate::windows::launcher::gadget_view::stack::{
    MAX_STACK, OpenOrigin, RequestedView, StackLevel,
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_base::settings::keys::EscapeMode;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_ui::Effect;

// =========================================================
// Escape and the view stack
// =========================================================

/// The row keyed `key` of the fruit list, as a view stack remembers it.
fn remembered_fruit(key: &str) -> RememberedItem {
    RememberedItem {
        key_path: "fruit".into(),
        key: key.into(),
    }
}

#[gpui::test]
fn escape_on_a_search_prefix_list_clears_the_whole_query_then_dismisses(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, ":smile", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn escape_by_prefix_on_a_search_prefix_list_clears_the_query_then_the_prefix_then_dismisses(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn a_refused_shortcut_view_after_a_search_prefix_leaves_escape_to_dismiss(cx: &mut TestAppContext) {
    let port = Arc::new(stacking().lacking_view("entry"));
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, ":", cx);

    open_from(&launcher, request("entry", ""), OpenOrigin::Shortcut, cx);

    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn going_back_to_a_search_prefix_list_keeps_the_prefix_for_escape(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), ":smile");
    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
}

#[gpui::test]
fn a_view_that_ends_over_a_search_prefix_list_keeps_the_prefix_for_escape(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);

    port.deliver(
        1,
        ViewMessage::Ended {
            session: SessionId(1),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), ":smile");
    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
}

#[gpui::test]
fn a_view_that_ends_over_a_prefix_view_shows_the_list_for_that_views_text(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);
    open_from(&launcher, request("entry", "h1"), OpenOrigin::View, cx);
    port.searches();

    port.deliver(
        2,
        ViewMessage::Ended {
            session: SessionId(2),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=2");
    assert_eq!(port.searches(), ["=2"]);
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn escape_on_a_prefix_view_clears_the_whole_field_and_closes_the_view(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn escape_on_a_bare_prefix_clears_it_and_closes_the_view(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::ClearQuery);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn escape_set_to_close_closes_from_a_search_prefix_a_prefix_view_and_a_stacked_view(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Close, cx);

    type_query(&launcher, ":smile", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "=2", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn the_escape_hint_follows_the_mode(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let hint = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| launcher.escape_hint(false, None, cx))
    };
    assert_eq!(hint(&launcher, cx), "Clear");
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    assert_eq!(hint(&launcher, cx), "Remove prefix");
    set_escape_mode(&launcher, EscapeMode::Close, cx);
    assert_eq!(hint(&launcher, cx), "Close");
}

#[gpui::test]
fn escape_by_prefix_on_a_prefix_view_clears_the_text_after_the_prefix_then_the_prefix(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, "=2", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "=");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn an_action_opened_view_goes_back_to_the_query_the_rows_and_the_row_it_came_from(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down down");
    port.calls();

    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    let calls = port.calls();
    assert_eq!(opened(&calls).len(), 1);
    assert_eq!(field(&launcher, cx), "", "the field holds the view's query");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Back);
    port.searches();

    escape(cx);

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    assert_eq!(field(&launcher, cx), "a");
    assert_eq!(port.searches(), ["a"]);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher.selected_entry().map(|entry| entry.id.clone())
    });
    assert_eq!(selected, Some(ItemId::new("gamma")), "the third row again");
}

#[gpui::test]
fn typing_in_a_view_an_action_opened_goes_to_the_view_without_routing(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    port.calls();
    let routes = port.routes_asked();

    type_query(&launcher, "=x", cx);

    assert_eq!(
        port.calls(),
        [ViewCall::Send(session(1), ViewInput::Query("=x".into()))]
    );
    assert_eq!(
        port.routes_asked(),
        routes,
        "no route for a view's own text"
    );
}

#[gpui::test]
fn back_from_a_view_opened_view_rebuilds_the_previous_view_once_without_routing(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    port.calls();
    let routes = port.routes_asked();
    let counter = launcher.update(cx, |_, cx| lifecycle::interaction(cx).current());

    escape(cx);

    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    let reopened = opened(&calls);
    assert_eq!(reopened.len(), 1, "exactly one open");
    assert_eq!(reopened[0].view, "calc");
    assert!(reopened[0].rebuild);
    assert_eq!(reopened[0].stamp, None);
    assert_eq!(
        reopened[0].remembered,
        Some(remembered_fruit("banana")),
        "a long list opens around the remembered item"
    );
    assert_eq!(port.routes_asked(), routes, "no route");
    assert_eq!(
        launcher.update(cx, |_, cx| lifecycle::interaction(cx).current()),
        counter,
        "the counter stays"
    );
    assert_eq!(field(&launcher, cx), "=");

    // The first tree of the rebuilt view selects the remembered item.
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(
        outcome(&launcher, cx),
        EscapeOutcome::ClearQuery,
        "the typed prefix view at the bottom keeps its Escape"
    );
}

#[gpui::test]
fn a_remembered_item_the_rebuilt_view_no_longer_has_leaves_the_first_row_selected(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);

    port.deliver(3, tree_update(3, 1, calc_tree(&["apple"], false), 0));
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

/// The `=` view rebuilt after an Escape from a view it opened, with
/// banana remembered and no tree yet.
fn rebuilding_with_banana_remembered(
    cx: &mut TestAppContext,
) -> (Arc<FakeLauncher>, Entity<Launcher>, &mut VisualTestContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);
    assert!(launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.remembered == Some(remembered_fruit("banana")))
    }));
    (port, launcher, cx)
}

#[gpui::test]
fn the_first_tree_of_a_rebuild_without_the_remembered_item_takes_enter_at_once(
    cx: &mut TestAppContext,
) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);
    let mut rebuilt = tree_update(3, 1, calc_tree(&["apple"], false), 0);
    if let ViewMessage::Update { entry, .. } = &mut rebuilt {
        *entry = UpdateEntry::Rebuild;
    }
    port.deliver(3, rebuilt);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn typing_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    // The answer to the typing still holds banana.
    type_query(&launcher, "=an", cx);
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_query_the_gadget_sets_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        3,
        view_update(
            3,
            1,
            None,
            vec![Effect::SetQuery("an".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    // The answer to the new query still holds banana.
    port.deliver(
        3,
        tree_update(3, 2, calc_tree(&["apple", "banana"], false), 1),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_move_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    press(cx, "down");
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn the_pointer_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(3),
            "view:3/fruit/apple",
            gpui::Point::default(),
            None,
            cx,
        );
    });
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_rebuild_that_fails_goes_one_more_level_back_with_the_gadgets_reason(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    escape(cx);
    port.searches();

    port.deliver(
        3,
        ViewMessage::Failed {
            session: SessionId(3),
            reason: "no entry".into(),
        },
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert_eq!(port.searches(), ["a"]);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: Could not open the view: no entry".to_owned())
    );
}

#[gpui::test]
fn a_rebuild_the_host_refuses_goes_one_more_level_back(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.refuse_views();
    port.searches();

    escape(cx);

    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert_eq!(port.searches(), ["a"]);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: Could not open the view: the gadget is not running".to_owned())
    );
}

#[gpui::test]
fn the_record_of_a_refused_open_says_why_in_words(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    port.refuse_views();

    let records = crate::test_support::log_capture::logged_during(|| {
        open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    });

    let record = records
        .iter()
        .find(|record| record.level == log::Level::Warn)
        .expect("the refusal is recorded");
    assert_eq!(
        record.message,
        "Could not open the view entry: the gadget is not running"
    );
    assert_eq!(record.field("reason"), "the gadget is not running");
}

#[gpui::test]
fn a_full_stack_replaces_its_top_and_a_dismiss_clears_it(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("v0", ""), OpenOrigin::Results, cx);
    for level in 1..=6 {
        open_from(
            &launcher,
            request(&format!("v{level}"), ""),
            OpenOrigin::View,
            cx,
        );
    }
    let stack = launcher.read_with(cx, |launcher, _| launcher.stack.clone());
    assert_eq!(stack.len(), MAX_STACK);
    assert!(
        matches!(&stack[0], StackLevel::Results { .. }),
        "the bottom stays"
    );

    launcher.update_in(cx, |launcher, window, cx| launcher.reset(window, cx));
    cx.run_until_parked();
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.stack.is_empty());
        assert!(launcher.view.is_none());
    });
}

#[gpui::test]
fn a_view_with_a_prefix_opens_by_action_as_if_typed_and_clears_the_stack(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);

    open_from(&launcher, request("calc", "2"), OpenOrigin::Results, cx);

    assert_eq!(field(&launcher, cx), "=2");
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.stack.is_empty());
        assert!(matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Prefix { .. })
        ));
    });
    // As if typed: Escape clears the field and closes the view, with no
    // way back to the result list.
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[test]
fn a_requested_view_takes_over_the_request_and_opens_without_a_text_by_default() {
    let mut asked = ViewRequest::named("history");
    let expected = request("history", "");
    assert_eq!(
        RequestedView::of(gid("calculator"), asked.clone()),
        expected
    );

    asked.argument = Some("h7".into());
    asked.query = Some("q".into());
    let expected = RequestedView {
        argument: Some("h7".into()),
        query: "q".into(),
        ..expected
    };
    assert_eq!(RequestedView::of(gid("calculator"), asked), expected);
}

#[gpui::test]
fn an_open_with_an_argument_reaches_the_host(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    open_from(
        &launcher,
        RequestedView {
            argument: Some("h7".into()),
            ..request("entry", "")
        },
        OpenOrigin::Results,
        cx,
    );
    let calls = port.calls();
    assert_eq!(opened(&calls)[0].argument.as_deref(), Some("h7"));
}

#[gpui::test]
fn escape_at_a_shortcut_opened_view_dismisses(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Shortcut, cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "x", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::ClearQuery);
}

#[gpui::test]
fn an_ended_action_opened_view_returns_to_its_result_list(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.searches();

    port.deliver(
        2,
        ViewMessage::Ended {
            session: SessionId(2),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert!(launcher.stack.is_empty());
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("calculator: The gadget stopped working")
        );
    });
    assert_eq!(field(&launcher, cx), "a");
    assert_eq!(port.searches(), ["a"]);
}

#[gpui::test]
fn a_view_whose_prefix_routes_to_another_view_stacks_instead_of_taking_the_prefix(
    cx: &mut TestAppContext,
) {
    // `entry` declares `=`, but `=` leads to `calc`: typing the prefix
    // would not open `entry`, so an open-view of it must not type it.
    let port = Arc::new(
        FakeLauncher::default()
            .opening_views()
            .routing("=", "calculator", "calc")
            .listing(rows(&["alpha"]))
            .declaring("=", "calculator", "entry"),
    );
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    port.calls();

    open_from(&launcher, request("entry", "7"), OpenOrigin::Results, cx);

    assert_eq!(
        opened_query(&port.calls()),
        [("entry".to_owned(), "7".to_owned())]
    );
    assert_eq!(field(&launcher, cx), "7", "no prefix in the field");
    assert!(launcher.read_with(cx, |launcher, _| {
        matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Action)
        )
    }));
}
