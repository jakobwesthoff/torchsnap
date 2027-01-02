// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The preview of a selected entry's query.

use super::super::*;
use super::support::*;
use crate::test_support::launcher::FakeLauncher;
use crate::windows::launcher::Launcher;
use crate::windows::launcher::escape::EscapeOutcome;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_base::settings::keys::EscapeMode;
use torchsnap_ui_kit::components::{ListEntry, list_entry};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Primitive};

// =========================================================
// A selected entry's query preview
// =========================================================

/// A fruit list whose rows carry the given previews, a row's last flag
/// disabling it. The first row has a preview, as an emoji picker's first
/// cell has, and the third has none, as the calculator's live result has
/// none.
fn previewed_tree() -> (Arc<ViewTree>, bool) {
    let rows = [
        ("apple", Some("1+1"), false),
        ("banana", Some("12*7"), false),
        ("cherry", None, false),
        ("durian", Some("9"), true),
    ]
    .into_iter()
    .map(|(key, preview, disabled)| {
        let mut entry = list_entry(ListEntry {
            actions: Actions::new().primary("Paste", format!("paste {key}")),
            query_preview: preview.map(Line::sanitized),
            ..ListEntry::new(key, Line::sanitized(key))
        });
        if let Primitive::Actionable(props) = &mut entry {
            props.disabled = disabled;
        }
        entry
    })
    .collect();
    (checked(rows_list("fruit", rows)), false)
}

/// A launcher on `=` with the previewed fruit as its first tree. The
/// field holds "=" and the selection rests on the first row, which the
/// user did not choose.
fn on_previewed<'a>(
    port: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, previewed_tree(), 0));
    settle(cx);
    port.calls();
    (launcher, cx)
}

/// What the field would show instead of its own text.
fn preview(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        let text = launcher.input.read(cx).text();
        launcher
            .view
            .as_ref()?
            .query_preview(text, None)
            .map(|preview| preview.to_string())
    })
}

fn view_query(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().map(|open| open.query.clone())
    })
}

#[gpui::test]
fn a_new_view_selects_its_first_entry_without_previewing_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    assert_eq!(preview(&launcher, cx), None, "the user chose nothing yet");
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn moving_onto_an_entry_previews_it_behind_the_prefix_without_a_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(preview(&launcher, cx).as_deref(), Some("=12*7"));
    assert_eq!(
        field(&launcher, cx),
        "=",
        "the field's text stays the query"
    );
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
    assert_eq!(sends(&port.calls()), [], "the view heard nothing");

    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(preview(&launcher, cx), None, "no preview on this entry");

    press(cx, "up");
    press(cx, "up");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    assert_eq!(
        preview(&launcher, cx).as_deref(),
        Some("=1+1"),
        "moved back"
    );
}

#[gpui::test]
fn a_disabled_entry_has_no_preview(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    press(cx, "down");
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("durian"));
    assert_eq!(preview(&launcher, cx), None);
}

#[gpui::test]
fn the_first_edit_adopts_the_preview_and_sends_one_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");

    cx.simulate_input("+1");
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=12*7+1");
    assert_eq!(
        sends(&port.calls()),
        [
            ViewInput::Query("12*7+".into()),
            ViewInput::Query("12*7+1".into())
        ],
        "one query per typed character, as without a preview"
    );
    assert_eq!(view_query(&launcher, cx).as_deref(), Some("12*7+1"));
    assert_eq!(preview(&launcher, cx), None);
}

#[gpui::test]
fn the_entry_of_the_old_tree_does_not_preview_over_the_typed_text(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    cx.simulate_input("x");
    cx.run_until_parked();
    port.calls();
    assert_eq!(preview(&launcher, cx), None, "typing ends the preview");

    // The new tree has not arrived. A move selects a row of the old one,
    // whose preview would cover "=12*7x".
    press(cx, "down");
    assert_eq!(preview(&launcher, cx), None);
    assert_eq!(field(&launcher, cx), "=12*7x");
}

#[gpui::test]
fn a_cursor_key_adopts_the_preview_silently_and_the_list_keeps_moving(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");

    press(cx, "left");
    assert_eq!(field(&launcher, cx), "=12*7");
    assert_eq!(sends(&port.calls()), [], "a move is no edit");
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
    assert_eq!(preview(&launcher, cx), None, "the field holds its own text");

    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(
        field(&launcher, cx),
        "=12*7",
        "the list moves, the text stays"
    );
    assert_eq!(preview(&launcher, cx), None);

    // The cursor stands before the 7, so the edit removes the star.
    press(cx, "backspace");
    assert_eq!(field(&launcher, cx), "=127");
    assert_eq!(sends(&port.calls()), [ViewInput::Query("127".into())]);
}

#[gpui::test]
fn escape_dismisses_a_shown_preview_until_the_selection_moves(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    press(cx, "down");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::RestoreQuery);
    assert_eq!(escape_hint(&launcher, cx), "Show search");

    escape(cx);
    assert_eq!(preview(&launcher, cx), None);
    assert_eq!(field(&launcher, cx), "=");
    assert_eq!(sends(&port.calls()), []);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(
        outcome(&launcher, cx),
        EscapeOutcome::RemovePrefix,
        "the next press does what the mode says"
    );

    press(cx, "up");
    assert_eq!(preview(&launcher, cx).as_deref(), Some("=1+1"));
}

#[gpui::test]
fn escape_after_a_silent_adoption_puts_the_query_back_without_telling_the_view(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    press(cx, "left");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::RestoreQuery);

    escape(cx);

    assert_eq!(field(&launcher, cx), "=");
    assert_eq!(sends(&port.calls()), []);
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
}

#[gpui::test]
fn a_new_query_clears_the_move_and_the_dismissal(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    escape(cx);

    type_query(&launcher, "=b", cx);
    assert_eq!(view_query(&launcher, cx).as_deref(), Some("b"));
    assert_eq!(preview(&launcher, cx), None);
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        assert!(!open.selection_moved && !open.preview_dismissed);
    });
}
