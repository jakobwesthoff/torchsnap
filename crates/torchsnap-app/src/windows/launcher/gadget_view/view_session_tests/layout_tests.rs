// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The view's height and the footer.

use super::super::*;
use super::support::*;
use crate::test_support::launcher::FakeLauncher;
use crate::windows::launcher::{CHANGE_DELAY, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_ui_kit::Actions;
use torchsnap_ui_kit::components::{ListEntry, list_entry};
use torchsnap_ui_kit::text::Line;

// =========================================================
// Tab through a view's links
// =========================================================

/// The view of a gadget that has nothing to list: an empty state that
/// runs `actions`, which is the view's only stop.
fn lone_empty_state_view(actions: Actions<String>) -> Arc<ViewTree> {
    use torchsnap_ui_kit::components::{EmptyState, empty_state};

    checked(column(vec![empty_state(EmptyState {
        actions: Some(("retry".into(), actions)),
        ..EmptyState::new(Line::sanitized("Nothing here"))
    })]))
}

// =========================================================
// The view's height: its content's, at most the area (ADR 49)
// =========================================================

/// `children` in a column whose root asks for the whole area.
fn whole_area(children: Vec<Tree>) -> Tree {
    let Tree::Div(mut root) = column(children) else {
        unreachable!("a column is a div");
    };
    root.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    Tree::Div(root)
}

#[gpui::test]
fn a_view_is_as_tall_as_its_content_and_the_card_follows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(tree(&["milk", "eggs"])), None, None, 0),
    );
    settle(cx);

    assert_eq!(
        area_height(cx),
        2.0 * torchsnap_ui_kit::components::EntrySize::Single.height()
    );
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    let area = cx.debug_bounds("view-area").expect("the view is drawn");
    assert_eq!(
        card.bottom() - area.bottom(),
        gpui::px(crate::windows::launcher::components::LauncherFooter::HEIGHT),
        "the card ends with the footer under the two rows"
    );
}

#[gpui::test]
fn a_view_taller_than_the_area_stops_at_it_and_its_list_scrolls(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let notes: Vec<String> = (0..60).map(|n| format!("n{n}")).collect();
    let notes: Vec<&str> = notes.iter().map(String::as_str).collect();
    port.deliver(1, update(1, 1, Some(tree(&notes)), None, None, 0));
    settle(cx);

    assert_eq!(area_height(cx), FULL_AREA);
    let (viewport, scrolls_by) = launcher.read_with(cx, |launcher, _| {
        let handle = launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.report.scroll_handle("view:1/notes"))
            .expect("the list scrolls");
        (
            f32::from(handle.bounds().size.height),
            f32::from(handle.max_offset().y),
        )
    });
    assert_eq!(viewport, FULL_AREA, "the list ends with the area");
    assert!(scrolls_by > 0.0, "the rows past the area scroll into it");
}

#[gpui::test]
fn a_view_whose_root_asks_for_all_of_the_height_gets_the_whole_area(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let notes = whole_area(vec![text("Notes")]);
    port.deliver(1, update(1, 1, Some(checked(notes)), None, None, 0));
    settle(cx);

    assert_eq!(area_height(cx), FULL_AREA);
}

// =========================================================
// The footer's hints run what their keys run when clicked
// =========================================================

/// A label that, in five hints, leaves no room for the Escape hint after
/// them.
const WIDE_LABEL: &str = "a label wide enough to push the hints behind it off the line";

/// One book whose five other slots all carry `WIDE_LABEL`. The card is one
/// row high, and the list of the hidden hints reaches out of it.
fn wide_view() -> Arc<ViewTree> {
    let wide = |command: &str| torchsnap_ui_kit::Action::labeled(WIDE_LABEL, command.to_owned());
    checked(rows_list(
        "books",
        vec![list_entry(ListEntry {
            actions: Actions::new()
                .primary("Open", "open dune".to_owned())
                .secondary(WIDE_LABEL, "second dune".to_owned())
                .copy(wide("copy dune"))
                .reveal(wide("reveal dune"))
                .delete(wide("delete dune"))
                .open_settings(wide("settings dune")),
            ..ListEntry::new("dune", Line::sanitized("dune"))
        })],
    ))
}

fn on_wide_view<'a>(
    port: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(1, 1, Some(wide_view()), Vec::new(), Origin::Launcher),
    );
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn the_escape_hint_of_a_view_runs_cancel_when_clicked(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_wide_view(&port, cx);
    let hints = launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher.view_footer(in_content, Some(window), cx).hints
    });
    let escape = hints.last().expect("the footer ends in Escape's hint");
    assert_eq!(
        escape.action,
        Some(torchsnap_ui::layout::HintAction::new(
            crate::windows::launcher::keys::Cancel
        ))
    );
}

#[gpui::test]
fn the_scroll_hint_of_a_view_runs_scroll_down_when_clicked(cx: &mut TestAppContext) {
    let (_, launcher, cx) = on_list_with_detail(60, cx);
    let hints = launcher.read_with(cx, |launcher, cx| {
        launcher.view_footer(false, None, cx).hints
    });
    let scroll = hints
        .iter()
        .find(|hint| hint.label == "Scroll")
        .expect("a long detail has a Scroll hint");
    assert_eq!(
        scroll.action,
        Some(torchsnap_ui::layout::HintAction::new(
            crate::windows::launcher::keys::ScrollDetail(true)
        ))
    );
}

#[gpui::test]
fn in_a_view_the_hidden_escape_row_does_what_escape_does(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_wide_view(&port, cx);
    assert_eq!(field(&launcher, cx), "=");
    let more = cx
        .debug_bounds("launcher-footer-more")
        .expect("the wide labels hide hints");
    cx.simulate_mouse_move(more.center(), None, gpui::Modifiers::none());
    let last_row = (0..6)
        .rev()
        .find_map(|index| {
            let name: &'static str = Box::leak(format!("launcher-footer-hidden-{index}").into());
            cx.debug_bounds(name)
        })
        .expect("the list holds rows");

    cx.simulate_click(last_row.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    // As Escape on a prefix view: the whole field goes and the view closes.
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

// =========================================================
// The footer
// =========================================================

#[gpui::test]
fn the_footer_shows_the_slots_of_the_selected_actionable(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    let primary = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.footer_state(None, gpui::OperatingSystem::Mac).primary)
                .map(|hint| hint.label)
        })
    };
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Copy"));
    cx.simulate_keystrokes("down");
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Paste"));
}

#[gpui::test]
fn the_footer_names_the_actions_of_a_views_lone_empty_state(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let actions = Actions::new()
        .primary("Retry", "retry".to_owned())
        .secondary("Report", "report".to_owned());
    port.deliver(
        1,
        update(1, 1, Some(lone_empty_state_view(actions)), None, None, 0),
    );
    settle(cx);

    assert_eq!(footer_primary(&launcher, cx).as_deref(), Some("Retry"));
}

#[gpui::test]
fn a_views_lone_empty_state_without_actions_names_none(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(lone_empty_state_view(Actions::new())),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    assert_eq!(footer_primary(&launcher, cx), None);
}
