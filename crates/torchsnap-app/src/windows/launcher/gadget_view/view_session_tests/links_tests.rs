// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Links in a view's markdown.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::{CHANGE_DELAY, CHANGED_NOTICE, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::time::Duration;
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::{Actions, Slot};

// =========================================================
// Markdown links
// =========================================================

/// The UI tree path of the markdown of [`link_view`].
const NOTES: &str = "/#0/notes/#0";

fn opened_links(calls: &[ViewCall]) -> Vec<(u64, String, usize)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::OpenLink {
                version,
                path,
                index,
                ..
            } => Some((*version, path.clone(), *index)),
            _ => None,
        })
        .collect()
}

/// Clicks the start of the markdown's paragraph, where its second link is.
fn click_second_link(cx: &mut VisualTestContext) {
    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the paragraph is drawn");
    cx.simulate_click(
        paragraph.origin + gpui::point(gpui::px(3.), gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
}

#[gpui::test]
fn a_link_click_the_host_refuses_is_dropped_and_logged(cx: &mut TestAppContext) {
    let port = calc();
    port.views.refuse_links();
    let (launcher, cx) = launcher_over(port.clone(), cx);
    paint_link_view(&port, &launcher, cx);
    port.calls();

    let records = crate::test_support::log_capture::logged_during(|| click_second_link(cx));

    let dropped: Vec<&str> = records
        .iter()
        .map(|record| record.message.as_str())
        .filter(|message| message.contains("Did not open link"))
        .collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(
        dropped[0].contains(&format!("link 1 of {NOTES}")),
        "{dropped:?}"
    );
}

#[gpui::test]
fn a_click_on_a_link_asks_the_host_to_open_it_by_its_path_and_index_in_the_painted_tree(
    cx: &mut TestAppContext,
) {
    let (port, _launcher, cx) = on_link_view(cx);
    click_second_link(cx);
    let calls = port.calls();
    assert_eq!(opened_links(&calls), [(1, NOTES.to_owned(), 1)]);
    assert!(
        activations(&calls).is_empty(),
        "the link runs no actionable"
    );
}

#[gpui::test]
fn a_link_waits_out_the_dwell_of_a_change_the_user_did_not_make(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    // The view changes the selected row on its own.
    port.deliver(
        1,
        view_update(1, 2, Some(link_view("5")), Vec::new(), Origin::Gadget),
    );
    settle(cx);

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(1));
    click_second_link(cx);
    assert!(opened_links(&port.calls()).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    click_second_link(cx);
    assert_eq!(opened_links(&port.calls()), [(2, NOTES.to_owned(), 1)]);
}

#[gpui::test]
fn a_link_click_of_a_session_that_is_no_longer_shown_opens_nothing(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    let shown = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().expect("a view").session.id().0
    });

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link(SessionId(shown + 1), 1, NOTES, 1, None, cx)
    });
    assert!(
        opened_links(&port.calls()).is_empty(),
        "an older session's click ran"
    );

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link(SessionId(shown), 1, NOTES, 1, None, cx)
    });
    assert_eq!(opened_links(&port.calls()).len(), 1);
}

/// The link view with a confirmation waiting on its row.
fn link_view_asking(
    cx: &mut TestAppContext,
) -> (Arc<FakeLauncher>, Entity<Launcher>, &mut VisualTestContext) {
    let (port, launcher, cx) = on_link_view(cx);
    launcher.update(cx, |launcher, cx| {
        let tree = link_view("4");
        let path = "/#0/#0/fruit/result";
        launcher.ask(
            Confirmation {
                slot: Slot::Delete,
                label: "Delete".into(),
                title: "4".into(),
                target: ConfirmTarget::ViewActionable {
                    version: 1,
                    path: path.into(),
                    shown: node_at(&tree.tree, path)
                        .cloned()
                        .expect("the tree holds the row"),
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    port.calls();
    (port, launcher, cx)
}

#[gpui::test]
fn tab_and_return_under_a_waiting_confirmation_open_no_link(cx: &mut TestAppContext) {
    let (port, launcher, cx) = link_view_asking(cx);

    for _ in 0..3 {
        tab(cx);
        press_and_release(cx, "enter");
        // Return on Cancel ends the question; ask again for the next lap.
        if !waiting(&launcher, cx) {
            break;
        }
    }

    assert!(
        opened_links(&port.calls()).is_empty(),
        "a link below the confirmation opened"
    );
}

#[gpui::test]
fn a_click_through_the_scrim_on_a_link_opens_nothing(cx: &mut TestAppContext) {
    let (port, _launcher, cx) = link_view_asking(cx);
    click_second_link(cx);
    assert!(opened_links(&port.calls()).is_empty());
}

#[gpui::test]
fn a_link_inside_an_actionable_opens_through_the_host_and_a_click_beside_it_runs_the_actionable(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui_kit::primitives::{ActionableProps, MarkdownProps};

    const NOTE: &str = "[docs](https://example.com/docs) and more";
    let docs = Tree::from(ActionableProps {
        key: "docs".into(),
        label: Line::sanitized("Docs"),
        actions: Actions::new().primary("Copy", "copy".to_owned()),
        disabled: false,
        query_preview: None,
        child: keyed(
            "note",
            Tree::from(MarkdownProps {
                source: Block::sanitized(NOTE),
            }),
        ),
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![docs]))), None, None, 0),
    );
    settle(cx);
    port.calls();

    // The paragraph starts with the note's one link.
    click_second_link(cx);
    let calls = port.calls();
    assert_eq!(
        opened_links(&calls),
        [(1, "/#0/docs/note/#0".to_owned(), 0)]
    );
    assert!(activations(&calls).is_empty(), "the link runs nothing else");

    let actionable = cx.debug_bounds("docs").expect("the actionable is drawn");
    cx.simulate_click(
        gpui::point(
            actionable.origin.x + actionable.size.width - gpui::px(4.),
            actionable.center().y,
        ),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(
        activations(&calls),
        [(1, "/#0/docs".to_owned(), Slot::Primary)]
    );
    assert!(opened_links(&calls).is_empty(), "the click opens no link");
}

// =========================================================
// Tab through a view's links
// =========================================================

#[gpui::test]
fn tab_reaches_a_views_links_in_reading_order_and_return_opens_the_focused_one(
    cx: &mut TestAppContext,
) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();

    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#0/fruit"),
        "the list comes first"
    );
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached the first link");
    tab(cx);
    press_and_release(cx, "enter");

    let calls = port.calls();
    assert_eq!(
        opened_links(&calls),
        [(1, NOTES.to_owned(), 1)],
        "the third Tab reached the second link"
    );
    assert!(activations(&calls).is_empty(), "Return ran the row too");
}

#[gpui::test]
fn the_footer_says_where_the_focused_link_goes(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_link_view(cx);
    assert_eq!(footer_primary(&launcher, cx).as_deref(), Some("Copy"));

    tab(cx);
    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com")
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Copy"),
        "focus left the link"
    );
}

#[gpui::test]
fn a_focused_link_keeps_focus_when_the_next_tree_holds_it_again(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(1, update(1, 2, Some(link_view("5")), None, None, 0));
    settle(cx);

    assert!(in_content(&launcher, cx), "the link lost focus");
}

#[gpui::test]
fn a_focused_link_the_next_tree_drops_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(1, tree_update(1, 2, calc_tree(&["apple"], false), 0));
    settle(cx);

    assert!(field_focused(&launcher, cx));
}

#[test]
fn a_long_host_is_cut_from_the_front() {
    assert_eq!(
        crate::windows::launcher::view::elided_host("example.com"),
        "example.com"
    );
    let long = format!("{}.example.com", "a".repeat(60));
    let elided = crate::windows::launcher::view::elided_host(&long);
    assert_eq!(elided.chars().count(), 40);
    assert!(elided.starts_with('…'));
    assert!(elided.ends_with(".example.com"));
}

#[gpui::test]
fn the_tab_walk_takes_a_views_links_in_the_order_the_view_shows_them_and_passes_an_actionables(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui_kit::primitives::{ActionableProps, MarkdownProps};

    const HEAD: &str = "[head](https://head.example.net/) above";
    const NOTE: &str = "[docs](https://docs.example.org/start) and more";
    let markdown = |source: &str| {
        Tree::from(MarkdownProps {
            source: Block::sanitized(source),
        })
    };
    // A link above a lone actionable whose child holds a link, and the
    // markdown of `LINKS` below it. The actionable's child is a leaf of the
    // stop walk, so its link is clicked, never tabbed to.
    let docs = Tree::from(ActionableProps {
        key: "docs".into(),
        label: Line::sanitized("Docs"),
        actions: Actions::new().primary("Copy", "copy".to_owned()),
        disabled: false,
        query_preview: None,
        child: keyed("note", markdown(NOTE)),
    });
    let tree = checked(column(vec![
        keyed("head", markdown(HEAD)),
        docs,
        keyed("notes", markdown(LINKS)),
    ]));
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    port.calls();

    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens head.example.net"),
        "the link above the actionable comes first"
    );
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/docs"),
        "then the actionable"
    );
    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com"),
        "then the view's markdown below it, past the link inside the actionable"
    );
}
