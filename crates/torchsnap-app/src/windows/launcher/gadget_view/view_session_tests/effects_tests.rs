// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a view's effects do in the launcher.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::ids::gid;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::Launcher;
use crate::windows::launcher::escape::Activation;
use crate::windows::launcher::gadget_view::stack::OpenOrigin;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_base::settings::keys::EscapeMode;
use torchsnap_gadget_ui::Effect;

// =========================================================
// A view's effects in the launcher
// =========================================================

#[gpui::test]
fn a_set_query_writes_the_field_after_the_prefix_without_routing_or_counting(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let routes = port.state().routes_asked;
    let counter = latest(&launcher, cx);
    port.views.take_send_stamps();

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("2+".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=2+");
    assert_eq!(sends(&port.calls()), [ViewInput::Query("2+".into())]);
    assert_eq!(
        port.views.take_send_stamps(),
        [None],
        "the echo carries no stamp"
    );
    assert_eq!(latest(&launcher, cx), counter, "no interaction");
    assert_eq!(port.state().routes_asked, routes, "no route");
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.view.as_ref().map(|open| open.query.as_str()),
            Some("2+")
        );
    });
}

/// The field shows a control character as a space. The view's query takes
/// the same text, so the field does not look edited and Escape clears it.
#[gpui::test]
fn a_set_query_with_a_control_character_leaves_escape_working(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("a\n".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "=a ");

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
}

/// The same for the query an `open-view` brings, with the view's prefix in
/// the field and without one.
#[gpui::test]
fn an_open_view_with_a_control_character_in_its_query_leaves_escape_working(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);

    for (view, shown) in [("calc", "=a "), ("entry", "a ")] {
        open_from(&launcher, request(view, "a\n"), OpenOrigin::Shortcut, cx);
        assert_eq!(field(&launcher, cx), shown);

        escape(cx);
        assert_eq!(field(&launcher, cx), "", "{view}");
    }
}

/// The text the field shows for a control character is not the user's
/// typing.
#[gpui::test]
fn a_set_query_with_a_control_character_is_no_interaction(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let counter = latest(&launcher, cx);
    port.views.take_send_stamps();

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("a\n".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=a ");
    assert_eq!(
        port.views.take_send_stamps(),
        [None],
        "the echo carries no stamp"
    );
    assert_eq!(latest(&launcher, cx), counter, "no interaction");
}

#[gpui::test]
fn a_set_query_then_a_select_of_one_call_both_apply(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![
                Effect::SetQuery("x".into()),
                Effect::Select("cherry".into()),
            ],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=x");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
}

#[gpui::test]
fn a_set_query_or_select_of_an_older_interaction_is_dropped(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    type_query(&launcher, "=a", cx);
    port.calls();
    let stale = stamp_of(&launcher, 1, cx);

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![
                Effect::SetQuery("x".into()),
                Effect::Select("cherry".into()),
            ],
            Origin::User(stale),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=a");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    assert!(sends(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_of_a_key_the_view_does_not_show_leaves_the_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::Select("pear".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_only_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "=", "an unstamped close stays");

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stamp)),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

/// A typed view's `close` removes the prefix whatever Escape is set to:
/// the gadget's close never closes the launcher.
fn a_close_at_a_typed_view_removes_the_prefix_in(mode: EscapeMode, cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    set_escape_mode(&launcher, mode, cx);

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stamp)),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "", "{mode:?}");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_clears(cx: &mut TestAppContext) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Clear, cx);
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_clears_by_prefix(
    cx: &mut TestAppContext,
) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Prefix, cx);
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_closes(cx: &mut TestAppContext) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Close, cx);
}

#[gpui::test]
fn a_close_in_the_middle_of_the_stack_goes_back_when_escape_closes(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Close, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.calls();

    port.deliver(
        2,
        view_update(2, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();

    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    assert_eq!(opened(&calls)[0].view, "entry", "the level below rebuilt");
}

#[gpui::test]
fn a_close_in_the_middle_of_the_stack_goes_back_without_or_with_a_stale_stamp(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.calls();

    port.deliver(
        2,
        view_update(2, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    assert_eq!(opened(&calls)[0].view, "entry", "the level below rebuilt");

    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        3,
        view_update(3, 1, None, vec![Effect::CloseView], Origin::User(stale)),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn the_effects_after_one_that_replaced_the_view_are_dropped(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    port.calls();

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::CloseView, Effect::ShowMessage("late".into())],
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();

    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        None
    );
}

#[gpui::test]
fn a_message_shows_unless_its_interaction_is_old(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let footer = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| launcher.footer_text())
    };

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("ticked".into())],
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(footer(&launcher, cx).as_deref(), Some("calculator: ticked"));

    type_query(&launcher, "=2", cx);
    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("old".into())],
            Origin::User(stale),
        ),
    );
    cx.run_until_parked();
    assert_ne!(footer(&launcher, cx).as_deref(), Some("calculator: old"));

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("saved".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(footer(&launcher, cx).as_deref(), Some("calculator: saved"));
}

#[gpui::test]
fn an_open_settings_opens_the_gadgets_section(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::shell::registry;
    use crate::shell::spec::{OpenRequest, WindowId};

    let opened: Rc<RefCell<Vec<OpenRequest>>> = Rc::default();
    let record = opened.clone();
    cx.update(|cx| {
        registry::register_opener(
            WindowId::Settings,
            move |request, _| {
                record.borrow_mut().push(request);
                Ok(())
            },
            cx,
        );
    });
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::OpenSettings], Origin::User(stale)),
    );
    cx.run_until_parked();
    assert!(opened.borrow().is_empty());

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::OpenSettings], Origin::User(stamp)),
    );
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        [OpenRequest::Settings {
            section: Some("calculator".into())
        }]
    );
}

/// After a view an action of the list asked for did not come up: the list
/// is back with its query, its rows and its selected row, and no level is
/// left to go back to.
fn assert_back_on_the_list(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    assert_eq!(field(launcher, cx), "a");
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert!(launcher.stack.is_empty());
        assert_eq!(launcher.results.len(), 3);
        assert_eq!(
            launcher
                .selected_entry()
                .map(|entry| entry.title)
                .as_deref(),
            Some("beta")
        );
    });
}

#[gpui::test]
fn an_open_view_of_a_view_the_gadget_lacks_says_it_is_not_available(cx: &mut TestAppContext) {
    let port = Arc::new(ViewPort {
        missing: vec!["history".into()],
        ..Arc::into_inner(stack_port()).expect("the only handle")
    });
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("history", ""), OpenOrigin::Results, cx);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: this view is not available".to_owned())
    );
    assert_back_on_the_list(&launcher, cx);
}

#[gpui::test]
fn an_open_view_that_fails_in_the_gadget_goes_back_to_the_list_and_says_why(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("history", ""), OpenOrigin::Results, cx);

    port.deliver(
        1,
        ViewMessage::Failed {
            session: SessionId(1),
            reason: "no history".into(),
        },
    );
    cx.run_until_parked();

    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: no history".to_owned())
    );
    assert_back_on_the_list(&launcher, cx);
}

#[gpui::test]
fn a_shortcuts_view_shows_the_launcher_on_it_with_its_argument_and_query(cx: &mut TestAppContext) {
    let port = stack_port();
    let (handle, _fake) = shown_launcher(&port, cx);
    cx.update(lifecycle::hide);
    cx.run_until_parked();
    port.calls();

    cx.update(|cx| {
        crate::windows::launcher::show_with_view(
            gid("calculator"),
            torchsnap_gadget_ui::ViewRequest::named("entry")
                .argument("h7")
                .query("2"),
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.update(|cx| lifecycle::is_visible(cx)));
    // The show came inside the fade-out, so the view is in a new window.
    let replacement = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
    assert_ne!(replacement, handle, "the fading window came back");
    let mut window = VisualTestContext::from_window(replacement.into(), cx);
    let launcher = replacement.root(&mut window).expect("the root view");
    let calls = port.calls();
    let open = &opened(&calls)[0];
    assert_eq!(
        (
            open.view.as_str(),
            open.argument.as_deref(),
            open.query.as_str()
        ),
        ("entry", Some("h7"), "2")
    );
    assert!(open.stamp.is_some());
    assert_eq!(field(&launcher, &mut window), "2");
    assert!(launcher.read_with(&window, |launcher, _| {
        matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Shortcut)
        )
    }));
}

#[gpui::test]
fn a_close_at_a_shortcut_view_dismisses_only_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = stack_port();
    let (handle, _fake) = shown_launcher(&port, cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    cx.update(|cx| {
        crate::windows::launcher::show_with_view(
            gid("calculator"),
            torchsnap_gadget_ui::ViewRequest::named("entry"),
            cx,
        );
    });
    window.run_until_parked();

    let stale = stamp_of(&launcher, 1, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stale)),
    );
    window.run_until_parked();
    assert!(
        cx.update(|cx| lifecycle::is_visible(cx)),
        "a stale close stays"
    );

    let stamp = stamp_of(&launcher, 0, &mut window);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::CloseView, Effect::Dismiss],
            Origin::User(stamp),
        ),
    );
    window.run_until_parked();
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_dismiss_of_the_latest_interaction_hides_the_launcher(cx: &mut TestAppContext) {
    let port = calc();
    let (handle, _fake) = shown_launcher(&port, cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    let stale = stamp_of(&launcher, 1, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::Dismiss], Origin::User(stale)),
    );
    window.run_until_parked();
    assert!(cx.update(|cx| lifecycle::is_visible(cx)));

    let stamp = stamp_of(&launcher, 0, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::Dismiss], Origin::User(stamp)),
    );
    window.run_until_parked();
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

// =========================================================
// Messages nobody sees
// =========================================================

/// What the warnings say while the host delivers `message` to session 1.
fn warned_of(
    port: &Arc<ViewPort>,
    message: ViewMessage,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    crate::test_support::log_capture::logged_during(|| {
        port.deliver(1, message);
        cx.run_until_parked();
    })
    .into_iter()
    .filter(|record| record.level == log::Level::Warn)
    .map(|record| {
        assert_eq!(record.field("gadget"), "calculator");
        record.message
    })
    .collect()
}

#[gpui::test]
fn what_a_view_says_after_it_closed_is_recorded(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    type_query(&launcher, "", cx);
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));

    let saying = vec![
        Effect::ShowMessage("No answer from https://host.test/a?key=s3cret".into()),
        Effect::ShowMessage("again".into()),
    ];
    assert_eq!(
        warned_of(&port, view_update(1, 2, None, saying, Origin::Gadget), cx),
        [
            "Dropped a message of the gadget, 2 in all: the launcher closed the view. \
             It said: No answer from https://host.test/a"
        ]
    );
    assert_eq!(
        warned_of(&port, update(1, 2, None, None, Some("no network"), 0), cx),
        ["Dropped the failure of a view: the launcher closed the view. It said: no network"]
    );
    let failed = ViewMessage::Failed {
        session: SessionId(1),
        reason: "cannot open".into(),
    };
    assert_eq!(
        warned_of(&port, failed, cx),
        ["Dropped the failure of a view: the launcher closed the view. It said: cannot open"]
    );
}

#[gpui::test]
fn a_message_of_a_view_from_an_older_interaction_is_recorded(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    type_query(&launcher, "=2", cx);
    let stale = stamp_of(&launcher, 1, cx);

    let message = view_update(
        1,
        1,
        None,
        vec![Effect::ShowMessage("old".into())],
        Origin::User(stale),
    );

    assert_eq!(
        warned_of(&port, message, cx),
        ["Dropped a message of the gadget, 1 in all: the user did something since. It said: old"]
    );
}

#[gpui::test]
fn a_message_behind_the_close_of_its_view_is_recorded(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);

    let message = view_update(
        1,
        1,
        None,
        vec![Effect::CloseView, Effect::ShowMessage("late".into())],
        Origin::Gadget,
    );

    assert_eq!(
        warned_of(&port, message, cx),
        ["Dropped a message of the gadget, 1 in all: the launcher closed the view. It said: late"]
    );
}
