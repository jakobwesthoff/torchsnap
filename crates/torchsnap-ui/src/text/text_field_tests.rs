// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    ClipboardItem, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, OperatingSystem,
    TestAppContext, VisualTestContext, point, size,
};

use super::*;
use crate::actions::{FocusNext, FocusPrev, focus_keys, move_focus};

actions!(text_field_test, [HostCopy, HostConfirm, HostUp]);

/// A window root in a `Host` context that binds Cmd+C, Enter and Up
/// itself, so a test sees which keys the field passes on.
struct Host {
    field: Entity<TextField>,
    other: FocusHandle,
    copied: bool,
    confirmed: bool,
    up: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Host")
            .on_action(cx.listener(|this, _: &HostCopy, _, _| this.copied = true))
            .on_action(cx.listener(|this, _: &HostConfirm, _, _| this.confirmed = true))
            .on_action(cx.listener(|this, _: &HostUp, _, _| this.up = true))
            .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
            .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
            .child(self.field.clone())
            .child(div().id("other").track_focus(&self.other).h_4())
    }
}

/// The host with the macOS keys bound.
fn host(cx: &mut TestAppContext) -> (Entity<Host>, Entity<TextField>, &mut VisualTestContext) {
    host_on(OperatingSystem::Mac, cx)
}

/// The host with the keys of `os` bound; its own copy key is that
/// system's too.
fn host_on(
    os: OperatingSystem,
    cx: &mut TestAppContext,
) -> (Entity<Host>, Entity<TextField>, &mut VisualTestContext) {
    let host_copy = mac("cmd-c")
        .linux("ctrl-c")
        .on(os)
        .expect("both systems have a copy key");
    cx.update(|cx| {
        cx.bind_keys(keys().bindings(os));
        cx.bind_keys(focus_keys("Host").bindings(os));
        cx.bind_keys([
            gpui::KeyBinding::new(host_copy, HostCopy, Some("Host")),
            gpui::KeyBinding::new("enter", HostConfirm, Some("Host")),
            gpui::KeyBinding::new("up", HostUp, Some("Host")),
        ]);
    });
    let (host, cx) = cx.add_window_view(|window, cx| {
        let field = cx.new(|cx| TextField::new("query", "Search", window, cx));
        window.focus(&field.focus_handle(cx), cx);
        Host {
            field,
            other: cx.focus_handle().tab_stop(true),
            copied: false,
            confirmed: false,
            up: false,
        }
    });
    let field = host.read_with(cx, |host, _| host.field.clone());
    // GPUI reports focus changes only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (host, field, cx)
}

fn read(field: &Entity<TextField>, cx: &mut VisualTestContext) -> (String, Range<usize>) {
    field.read_with(cx, |field, _| {
        (field.text().to_string(), field.state().selection())
    })
}

fn set_text(field: &Entity<TextField>, text: &str, cx: &mut VisualTestContext) {
    field.update_in(cx, |field, window, cx| field.set_text(text, window, cx));
    cx.run_until_parked();
}

/// Records every event `field` emits.
fn record(
    field: &Entity<TextField>,
    cx: &mut VisualTestContext,
) -> (Rc<RefCell<Vec<TextFieldEvent>>>, gpui::Subscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = cx.update({
        let events = events.clone();
        let field = field.clone();
        move |_, cx| {
            cx.subscribe(&field, move |_, event: &TextFieldEvent, _| {
                events.borrow_mut().push(*event)
            })
        }
    });
    (events, subscription)
}

/// [`check_keys_on`] with the macOS keys.
fn check_keys(rows: &[(&str, &str, &str, Range<usize>)], cx: &mut TestAppContext) {
    check_keys_on(OperatingSystem::Mac, rows, cx);
}

/// Sets each row's text, presses its keys with the keys of `os` bound and
/// collects the rows whose text or selection differ.
fn check_keys_on(
    os: OperatingSystem,
    rows: &[(&str, &str, &str, Range<usize>)],
    cx: &mut TestAppContext,
) {
    let (_, field, cx) = host_on(os, cx);
    let failures: Vec<String> = rows
        .iter()
        .filter_map(|(before, keys, text, selection)| {
            set_text(&field, before, cx);
            cx.simulate_keystrokes(keys);
            let actual = read(&field, cx);
            (actual != (text.to_string(), selection.clone())).then(|| {
                format!("{before:?} {keys:?}: expected ({text:?}, {selection:?}), got {actual:?}")
            })
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

// =========================================================
// Keys
// =========================================================

#[gpui::test]
fn typing_inserts_text(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("ter");
    assert_eq!(read(&field, cx), ("ter".into(), 3..3));
}

#[gpui::test]
#[rustfmt::skip]
fn editing_and_movement_keys(cx: &mut TestAppContext) {
    check_keys(&[
        ("abc", "left backspace", "ac", 1..1),
        ("abc", "left left delete", "ac", 1..1),
        ("", "backspace delete", "", 0..0),
        ("ae\u{301}", "backspace", "a", 1..1),
        ("foo bar", "alt-left", "foo bar", 4..4),
        ("foo bar", "alt-left alt-left alt-right", "foo bar", 3..3),
        ("foo bar", "alt-backspace", "foo ", 4..4),
        ("foo bar", "cmd-left alt-delete", " bar", 0..0),
        ("foo bar", "cmd-left", "foo bar", 0..0),
        ("foo bar", "home end", "foo bar", 7..7),
        ("foo bar", "cmd-left cmd-right", "foo bar", 7..7),
        ("foo bar", "left cmd-backspace", "r", 0..0),
        ("foo bar", "shift-left shift-left", "foo bar", 5..7),
        ("foo bar", "shift-alt-left", "foo bar", 4..7),
        ("foo bar", "cmd-left shift-alt-right", "foo bar", 0..3),
        ("foo bar", "left shift-cmd-left", "foo bar", 0..6),
        ("foo bar", "cmd-left shift-cmd-right", "foo bar", 0..7),
        ("foo bar", "shift-home", "foo bar", 0..7),
        ("foo bar", "home shift-end", "foo bar", 0..7),
        ("foo bar", "cmd-left shift-right shift-right right", "foo bar", 2..2),
        ("foo bar", "cmd-a", "foo bar", 0..7),
        ("foo bar", "cmd-a backspace", "", 0..0),
    ], cx);
}

/// The five readline keys of the launcher (H11).
#[gpui::test]
#[rustfmt::skip]
fn readline_keys(cx: &mut TestAppContext) {
    check_keys(&[
        ("foo bar", "ctrl-a", "foo bar", 0..0),
        ("foo bar", "ctrl-a ctrl-e", "foo bar", 7..7),
        ("foo bar", "left left ctrl-u", "ar", 0..0),
        ("foo bar", "left left ctrl-k", "foo b", 5..5),
        ("foo bar baz", "ctrl-w", "foo bar ", 8..8),
        ("foo-bar baz ", "ctrl-w", "foo-bar ", 8..8),
    ], cx);
}

/// On Linux, Ctrl takes Option's place for words and Cmd's for the rest.
#[gpui::test]
#[rustfmt::skip]
fn editing_and_movement_keys_on_linux(cx: &mut TestAppContext) {
    check_keys_on(OperatingSystem::Linux, &[
        ("foo bar", "ctrl-left", "foo bar", 4..4),
        ("foo bar", "ctrl-left ctrl-left ctrl-right", "foo bar", 3..3),
        ("foo bar", "ctrl-backspace", "foo ", 4..4),
        ("foo bar", "home ctrl-delete", " bar", 0..0),
        ("foo bar", "ctrl-shift-left", "foo bar", 4..7),
        ("foo bar", "home ctrl-shift-right", "foo bar", 0..3),
        ("foo bar", "shift-home", "foo bar", 0..7),
        ("foo bar", "home shift-end", "foo bar", 0..7),
        ("foo bar", "ctrl-a", "foo bar", 0..7),
        ("foo bar", "ctrl-a backspace", "", 0..0),
    ], cx);
}

/// The macOS keys without a Linux counterpart are not bound on Linux:
/// Option and Cmd move nothing, and Ctrl+A selects all instead of
/// readline's Home, so the other readline keys stay unbound with it.
#[gpui::test]
#[rustfmt::skip]
fn the_macos_only_keys_do_nothing_on_linux(cx: &mut TestAppContext) {
    check_keys_on(OperatingSystem::Linux, &[
        ("foo bar", "alt-left", "foo bar", 7..7),
        ("foo bar", "alt-backspace", "foo bar", 7..7),
        ("foo bar", "cmd-left", "foo bar", 7..7),
        ("foo bar", "left cmd-backspace", "foo bar", 6..6),
        ("foo bar", "ctrl-e", "foo bar", 7..7),
        ("foo bar", "left left ctrl-u", "foo bar", 5..5),
        ("foo bar", "left left ctrl-k", "foo bar", 5..5),
        ("foo bar", "ctrl-w", "foo bar", 7..7),
    ], cx);
}

#[gpui::test]
fn keys_the_field_does_not_handle_reach_the_window(cx: &mut TestAppContext) {
    let (host, _, cx) = host(cx);
    cx.simulate_keystrokes("up");
    host.read_with(cx, |host, _| assert!(host.up));
}

// =========================================================
// Clipboard
// =========================================================

#[gpui::test]
fn cmd_c_copies_a_selection_and_falls_through_without_one(cx: &mut TestAppContext) {
    let (host, _, cx) = host(cx);
    cx.simulate_input("ma");
    cx.simulate_keystrokes("cmd-c");
    host.read_with(cx, |host, _| assert!(host.copied));
    assert_eq!(cx.read_from_clipboard(), None);

    host.update(cx, |host, _| host.copied = false);
    cx.simulate_keystrokes("cmd-a cmd-c");
    host.read_with(cx, |host, _| assert!(!host.copied));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("ma".into())
    );
}

#[gpui::test]
fn cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("abc");
    cx.simulate_keystrokes("cmd-a cmd-x");
    assert_eq!(read(&field, cx), ("".into(), 0..0));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("abc".into())
    );
    cx.simulate_keystrokes("cmd-v cmd-v");
    assert_eq!(read(&field, cx), ("abcabc".into(), 6..6));

    cx.write_to_clipboard(ClipboardItem::new_string("a\nb\tc".into()));
    cx.simulate_keystrokes("cmd-a cmd-v");
    assert_eq!(read(&field, cx), ("a b c".into(), 5..5));
}

#[gpui::test]
fn the_clipboard_keys_on_linux_hold_ctrl(cx: &mut TestAppContext) {
    let (host, field, cx) = host_on(OperatingSystem::Linux, cx);
    cx.simulate_input("abc");
    cx.simulate_keystrokes("ctrl-c");
    host.read_with(cx, |host, _| assert!(host.copied));

    host.update(cx, |host, _| host.copied = false);
    cx.simulate_keystrokes("ctrl-a ctrl-c");
    host.read_with(cx, |host, _| assert!(!host.copied));
    cx.simulate_keystrokes("ctrl-x");
    assert_eq!(read(&field, cx), ("".into(), 0..0));
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("abc".into())
    );
    cx.simulate_keystrokes("ctrl-v ctrl-v");
    assert_eq!(read(&field, cx), ("abcabc".into(), 6..6));
}

// =========================================================
// Undo, IME, events
// =========================================================

#[gpui::test]
fn cmd_z_undoes_and_shift_cmd_z_redoes(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("ab");
    cx.simulate_keystrokes("left");
    cx.simulate_input("x");
    assert_eq!(read(&field, cx), ("axb".into(), 2..2));
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(read(&field, cx), ("ab".into(), 1..1));
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(read(&field, cx), ("".into(), 0..0));
    cx.simulate_keystrokes("cmd-shift-z cmd-shift-z");
    assert_eq!(read(&field, cx), ("axb".into(), 2..2));
}

/// Ctrl+Shift+Z redoes on Linux, and Ctrl+Y does not.
#[gpui::test]
fn ctrl_z_undoes_and_ctrl_shift_z_redoes_on_linux(cx: &mut TestAppContext) {
    let (_, field, cx) = host_on(OperatingSystem::Linux, cx);
    cx.simulate_input("ab");
    cx.simulate_keystrokes("left");
    cx.simulate_input("x");
    cx.simulate_keystrokes("ctrl-z ctrl-z");
    assert_eq!(read(&field, cx), ("".into(), 0..0));
    cx.simulate_keystrokes("ctrl-y");
    assert_eq!(read(&field, cx), ("".into(), 0..0));
    cx.simulate_keystrokes("ctrl-shift-z ctrl-shift-z");
    assert_eq!(read(&field, cx), ("axb".into(), 2..2));
}

#[gpui::test]
fn ime_marked_text_is_replaced_by_the_committed_text(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    set_text(&field, "ab", cx);
    let (events, _subscription) = record(&field, cx);
    field.update_in(cx, |field, window, cx| {
        field.replace_and_mark_text_in_range(None, "かん", Some(1..1), window, cx);
        assert_eq!(field.text(), "abかん");
        // The platform counts in UTF-16 units.
        assert_eq!(field.marked_text_range(window, cx), Some(2..4));
        assert_eq!(
            field
                .selected_text_range(false, window, cx)
                .map(|s| s.range),
            Some(3..3)
        );
        assert_eq!(field.text_length_utf16(window, cx), Some(4));

        field.replace_text_in_range(None, "漢", window, cx);
        assert_eq!(field.text(), "ab漢");
        assert_eq!(field.marked_text_range(window, cx), None);

        let mut adjusted = None;
        assert_eq!(
            field.text_for_range(2..3, &mut adjusted, window, cx),
            Some("漢".into())
        );
        assert_eq!(adjusted, Some(2..3));

        field.set_selected_text_range(0..3, window, cx);
        assert_eq!(field.state().selection(), 0..5);
    });
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed; 2]);
}

#[gpui::test]
fn unmark_keeps_the_composed_text(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.update_in(cx, |field, window, cx| {
        field.replace_and_mark_text_in_range(None, "か", None, window, cx);
        field.unmark_text(window, cx);
        assert_eq!(field.text(), "か");
        assert_eq!(field.marked_text_range(window, cx), None);
    });
}

#[gpui::test]
fn events_fire_once_per_change(cx: &mut TestAppContext) {
    let (host, field, cx) = host(cx);
    let (events, _subscription) = record(&field, cx);
    cx.simulate_input("ab");
    cx.simulate_keystrokes("left right shift-left");
    cx.simulate_keystrokes("backspace");
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed; 3]);

    events.borrow_mut().clear();
    cx.simulate_keystrokes("enter");
    assert_eq!(*events.borrow(), [TextFieldEvent::Submitted]);
    // Enter is passed on after `Submitted`, so the window's own Enter
    // runs too.
    host.read_with(cx, |host, _| assert!(host.confirmed));

    events.borrow_mut().clear();
    set_text(&field, "x", cx);
    set_text(&field, "x", cx);
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed]);

    events.borrow_mut().clear();
    let other = host.read_with(cx, |host, _| host.other.clone());
    cx.update(|window, cx| window.focus(&other, cx));
    cx.run_until_parked();
    assert_eq!(*events.borrow(), [TextFieldEvent::Blurred]);
}

#[gpui::test]
fn set_text_is_no_undo_step(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("a");
    set_text(&field, "query", cx);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(read(&field, cx), ("query".into(), 5..5));
}

// =========================================================
// Disabled, focus, mouse, painting
// =========================================================

#[gpui::test]
fn a_disabled_field_takes_no_input_and_no_tab_stop(cx: &mut TestAppContext) {
    let (host, field, cx) = host(cx);
    set_text(&field, "ab", cx);
    field.update(cx, |field, cx| field.set_disabled(true, cx));
    cx.run_until_parked();
    cx.simulate_input("x");
    cx.simulate_keystrokes("backspace cmd-a");
    assert_eq!(read(&field, cx), ("ab".into(), 2..2));
    cx.simulate_keystrokes("up");
    host.read_with(cx, |host, _| assert!(host.up));

    let other = host.read_with(cx, |host, _| host.other.clone());
    let field_focus = field.read_with(cx, |field, cx| field.focus_handle(cx));
    cx.update(|window, cx| window.focus(&other, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert!(!cx.update(|window, _| field_focus.is_focused(window)));

    field.update(cx, |field, cx| field.set_disabled(false, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert!(cx.update(|window, _| field_focus.is_focused(window)));
}

#[gpui::test]
fn disabling_a_disabled_field_again_does_not_redraw(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    let redraws = Rc::new(RefCell::new(0));
    let counter = redraws.clone();
    let _subscription =
        cx.update(|_, cx| cx.observe(&field, move |_, _| *counter.borrow_mut() += 1));
    field.update(cx, |field, cx| field.set_disabled(false, cx));
    assert_eq!(*redraws.borrow(), 0);
    field.update(cx, |field, cx| field.set_disabled(true, cx));
    field.update(cx, |field, cx| field.set_disabled(true, cx));
    assert_eq!(*redraws.borrow(), 1);
}

/// The window position of the boundary before byte `index`, from the
/// layout the field painted.
fn position_of(
    field: &Entity<TextField>,
    index: usize,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    field.read_with(cx, |field, _| {
        let bounds = field.last_bounds.expect("the field has painted");
        let line = field.last_layout.as_ref().expect("the field has painted");
        point(
            bounds.left() + line.x_for_index(index),
            bounds.top() + bounds.size.height / 2.,
        )
    })
}

#[gpui::test]
fn the_mouse_places_extends_and_drags_the_selection(cx: &mut TestAppContext) {
    let (host, field, cx) = host(cx);
    set_text(&field, "hello world", cx);
    let other = host.read_with(cx, |host, _| host.other.clone());
    cx.update(|window, cx| window.focus(&other, cx));
    cx.run_until_parked();

    let at_2 = position_of(&field, 2, cx);
    cx.simulate_click(at_2, Modifiers::none());
    assert_eq!(read(&field, cx).1, 2..2);
    let field_focus = field.read_with(cx, |field, cx| field.focus_handle(cx));
    assert!(cx.update(|window, _| field_focus.is_focused(window)));

    let at_5 = position_of(&field, 5, cx);
    cx.simulate_click(at_5, Modifiers::shift());
    assert_eq!(read(&field, cx).1, 2..5);

    let at_0 = position_of(&field, 0, cx);
    let at_4 = position_of(&field, 4, cx);
    cx.simulate_mouse_down(at_0, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at_4, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at_4, MouseButton::Left, Modifiers::none());
    assert_eq!(read(&field, cx).1, 0..4);

    // Double click selects the word, triple click everything.
    let at_8 = position_of(&field, 8, cx);
    let expected = [8..8, 6..11, 0..11];
    for (click_count, expected) in (1..).zip(expected) {
        cx.simulate_event(MouseDownEvent {
            position: at_8,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at_8,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count,
        });
        assert_eq!(read(&field, cx).1, expected, "{click_count} clicks");
    }
}

#[gpui::test]
fn the_painted_colour_follows_placeholder_disabled_and_theme(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    let palette = cx.update(|_, cx| theme::palette(cx));
    let text_color = palette.text;
    field.update_in(cx, |field, window, cx| {
        field.set_placeholder("Name", cx);
        assert_eq!(
            field.display(None, &palette, text_color),
            ("Name".into(), palette.placeholder)
        );
        // A preview is painted as text, even over an empty field.
        let preview = SharedString::from("3+4");
        assert_eq!(
            field.display(Some(&preview), &palette, text_color),
            ("3+4".into(), text_color)
        );
        field.set_text("Ada", window, cx);
        assert_eq!(
            field.display(None, &palette, text_color),
            ("Ada".into(), text_color)
        );
        field.set_disabled(true, cx);
        assert_eq!(
            field.display(None, &palette, text_color),
            ("Ada".into(), palette.text_muted)
        );
    });
}

#[gpui::test]
fn only_the_composition_is_underlined(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    let summary = |field: &TextField| -> Vec<(usize, bool)> {
        let run = TextRun {
            len: field.text().len(),
            font: gpui::font("Inter"),
            color: theme::Colors::light().text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        field
            .runs(run)
            .iter()
            .map(|run| (run.len, run.underline.is_some()))
            .collect()
    };
    field.update_in(cx, |field, window, cx| {
        field.set_text("ab", window, cx);
        assert_eq!(summary(field), [(2, false)]);
        field.replace_and_mark_text_in_range(Some(1..1), "かん", None, window, cx);
        assert_eq!(summary(field), [(1, false), (6, true), (1, false)]);
        field.replace_and_mark_text_in_range(Some(0..4), "x", None, window, cx);
        assert_eq!(summary(field), [(1, true)]);
    });
}

#[gpui::test]
fn the_placeholder_shows_while_the_field_is_empty(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.update(cx, |field, cx| field.set_placeholder("Type to search", cx));
    cx.run_until_parked();
    let painted = |cx: &mut VisualTestContext| {
        field.read_with(cx, |field, _| {
            field.last_layout.as_ref().map(|line| line.text.to_string())
        })
    };
    assert_eq!(painted(cx), Some("Type to search".into()));
    cx.simulate_input("x");
    assert_eq!(painted(cx), Some("x".into()));
}

#[gpui::test]
fn the_field_names_its_role_and_label(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.read_with(cx, |field, _| {
        assert_eq!(
            field.accessible(),
            Accessible::labelled(Role::TextInput, "Search").valued("")
        );
    });
}

#[gpui::test]
fn the_field_exposes_what_was_typed_as_its_value(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("torch");
    field.read_with(cx, |field, _| {
        assert_eq!(field.accessible().value.as_deref(), Some("torch"));
    });
}

// =========================================================
// Text run, caret and placeholder for assistive technology
// =========================================================

#[test]
fn the_text_run_holds_the_line_and_one_length_per_grapheme() {
    // "a", e + combining accent (3 bytes), a CJK character (3 bytes),
    // an emoji (4 bytes).
    let text = "ae\u{301}\u{4e2d}\u{1f44d}";
    let run = text_run(text, None);
    assert_eq!(run.role(), Role::TextRun);
    assert_eq!(run.value(), Some(text));
    assert_eq!(run.character_lengths(), &[1, 3, 3, 4]);
}

#[test]
fn the_text_run_of_an_empty_field_has_no_characters() {
    let run = text_run("", None);
    assert_eq!(run.value(), Some(""));
    assert!(run.character_lengths().is_empty());
}

// =========================================================
// Where the text run is on screen
// =========================================================

/// `text` shaped by the test window's text system, like the field
/// shapes its display text.
fn shaped(text: &str, cx: &mut VisualTestContext) -> ShapedLine {
    cx.update(|window, _| {
        let runs = if text.is_empty() {
            Vec::new()
        } else {
            vec![TextRun {
                len: text.len(),
                font: gpui::font("Inter"),
                color: theme::Colors::light().text,
                background_color: None,
                underline: None,
                strikethrough: None,
            }]
        };
        window
            .text_system()
            .shape_line(SharedString::from(text.to_owned()), px(14.), &runs, None)
    })
}

/// A measure of `line` in a text element at (20, 10), 100 by 16
/// logical pixels.
fn measure_of(line: ShapedLine, scroll_x: f32, scale: f32) -> LineMeasure {
    LineMeasure {
        line,
        bounds: Bounds::new(point(px(20.), px(10.)), size(px(100.), px(16.))),
        scroll_x: px(scroll_x),
        scale,
    }
}

fn geometry_of(text: &str, measure: &LineMeasure) -> RunGeometry {
    RunGeometry::measure(text, measure).expect("the line shows this text")
}

#[gpui::test]
fn a_run_has_one_position_and_width_per_grapheme(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    // "a", e + combining accent, a CJK character, "x".
    let text = "ae\u{301}\u{4e2d}x";
    let measure = measure_of(shaped(text, cx), 0., 1.);
    let geometry = geometry_of(text, &measure);
    let run = text_run(text, Some(&geometry));

    let positions = run.character_positions().expect("positions are set");
    let widths = run.character_widths().expect("widths are set");
    assert_eq!(positions.len(), 4);
    assert_eq!(widths.len(), run.character_lengths().len());
    assert_eq!(positions[0], 0.);
    for index in 0..3 {
        assert!(
            positions[index] < positions[index + 1],
            "grapheme {index} starts left of grapheme {}",
            index + 1
        );
        assert!(
            (positions[index] + widths[index] - positions[index + 1]).abs() < 1e-3,
            "grapheme {index} ends where the next starts"
        );
    }
    let bounds = run.bounds().expect("bounds are set");
    let end = positions[3] + widths[3];
    assert!((end - (bounds.x1 - bounds.x0) as f32).abs() < 1e-3);
}

#[gpui::test]
fn the_run_bounds_are_window_relative_physical_pixels(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let line = shaped("torch", cx);
    let width = f32::from(line.width);
    let measure = measure_of(line, 0., 2.);
    let run = text_run("torch", Some(&geometry_of("torch", &measure)));
    let bounds = run.bounds().expect("bounds are set");
    assert_eq!((bounds.x0, bounds.y0, bounds.y1), (40., 20., 52.));
    assert!((bounds.x1 - (40. + f64::from(width) * 2.)).abs() < 1e-3);
}

#[gpui::test]
fn the_positions_scale_with_the_display(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let line = shaped("torch", cx);
    let one = geometry_of("torch", &measure_of(line.clone(), 0., 1.));
    let two = geometry_of("torch", &measure_of(line, 0., 2.));
    for (a, b) in one.positions.iter().zip(&two.positions) {
        assert!((a * 2. - b).abs() < 1e-3);
    }
    for (a, b) in one.widths.iter().zip(&two.widths) {
        assert!((a * 2. - b).abs() < 1e-3);
    }
}

#[gpui::test]
fn a_scrolled_field_moves_the_run_left_and_keeps_the_positions(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let line = shaped("torch", cx);
    let still = geometry_of("torch", &measure_of(line.clone(), 0., 2.));
    let scrolled = geometry_of("torch", &measure_of(line, 30., 2.));
    assert_eq!(still.bounds.x0 - scrolled.bounds.x0, 60.);
    assert_eq!(still.bounds.x1 - scrolled.bounds.x1, 60.);
    assert_eq!(still.positions, scrolled.positions);
}

#[gpui::test]
fn an_empty_field_has_a_zero_width_box_and_no_characters(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    // The line of an empty field shows the placeholder.
    let measure = measure_of(shaped("Search", cx), 0., 1.);
    let run = text_run("", Some(&geometry_of("", &measure)));
    let bounds = run.bounds().expect("bounds are set");
    assert_eq!((bounds.x0, bounds.x1), (20., 20.));
    assert_eq!((bounds.y0, bounds.y1), (10., 26.));
    assert_eq!(run.character_positions(), Some(&[][..]));
    assert_eq!(run.character_widths(), Some(&[][..]));
}

#[gpui::test]
fn a_run_with_geometry_declares_left_to_right(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let measure = measure_of(shaped("torch", cx), 0., 1.);
    let run = text_run("torch", Some(&geometry_of("torch", &measure)));
    assert_eq!(
        run.text_direction(),
        Some(gpui::accesskit::TextDirection::LeftToRight)
    );
}

#[test]
fn a_run_without_geometry_has_none_of_it() {
    let run = text_run("torch", None);
    assert_eq!(run.bounds(), None);
    assert_eq!(run.character_positions(), None);
    assert_eq!(run.character_widths(), None);
    assert!(run.word_starts().is_empty());
    assert_eq!(run.text_direction(), None);
}

#[gpui::test]
fn the_run_carries_the_word_starts(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let measure = measure_of(shaped("ab cd", cx), 0., 1.);
    let run = text_run("ab cd", Some(&geometry_of("ab cd", &measure)));
    assert_eq!(run.word_starts(), &[0, 3]);
}

#[test]
fn words_start_where_the_editor_words_start() {
    assert_eq!(word_starts("hello world"), [0, 6]);
}

#[test]
fn leading_spaces_and_punctuation_are_no_word_starts() {
    assert_eq!(word_starts("  hello, don't  x"), [2, 9, 16]);
}

#[test]
fn word_starts_count_graphemes_not_bytes_or_scalars() {
    // e + combining accent is one grapheme, three bytes, two scalars.
    assert_eq!(word_starts("e\u{301} yz"), [0, 2]);
    assert_eq!(word_starts("\u{1f44d} yz"), [2]);
}

#[test]
fn text_without_words_has_no_word_starts() {
    assert_eq!(word_starts(""), Vec::<u8>::new());
    assert_eq!(word_starts("  ..  "), Vec::<u8>::new());
}

#[test]
fn a_line_of_255_graphemes_keeps_its_word_starts() {
    let text = format!("ab {}", "c".repeat(252));
    assert_eq!(text.graphemes(true).count(), 255);
    assert_eq!(word_starts(&text), [0, 3]);
}

#[test]
fn a_line_of_256_graphemes_has_no_word_starts() {
    // The end caret of this run has index 256, which wraps to 0 as a u8.
    let text = format!("ab {}", "c".repeat(253));
    assert_eq!(text.graphemes(true).count(), 256);
    assert_eq!(word_starts(&text), Vec::<u8>::new());
}

#[gpui::test]
fn a_line_of_other_text_gives_no_geometry(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let measure = measure_of(shaped("torch", cx), 0., 1.);
    assert!(RunGeometry::measure("torches", &measure).is_none());
}

#[gpui::test]
fn a_stale_measure_leaves_the_characters_but_no_geometry(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let measure = measure_of(shaped("torch", cx), 0., 1.);
    let run = run_node("torches", Some(&measure));
    assert_eq!(run.value(), Some("torches"));
    assert_eq!(run.character_lengths().len(), 7);
    assert_eq!(run.bounds(), None);
    assert_eq!(run.character_positions(), None);
}

#[gpui::test]
fn a_measure_for_the_text_gives_the_run_its_geometry(cx: &mut TestAppContext) {
    let (_, _, cx) = host(cx);
    let measure = measure_of(shaped("torch", cx), 0., 1.);
    let run = run_node("torch", Some(&measure));
    assert_eq!(run.character_positions().map(<[f32]>::len), Some(5));
    assert!(run.bounds().is_some());
    assert!(run_node("torch", None).bounds().is_none());
}

#[test]
fn the_line_is_measured_only_for_a_connected_reader_and_never_masked() {
    assert!(should_measure(true, false));
    assert!(!should_measure(false, false));
    assert!(!should_measure(true, true));
    assert!(!should_measure(false, true));
}

#[test]
fn a_caret_is_a_collapsed_selection_counted_in_graphemes() {
    let run = gpui::accesskit::NodeId(7);
    // Byte 4 follows "ae\u{301}", which is two graphemes.
    let selection = text_selection(run, "ae\u{301}xy", 4..4, false);
    assert_eq!(selection.anchor.node, run);
    assert_eq!(selection.focus.node, run);
    assert_eq!(selection.anchor.character_index, 2);
    assert_eq!(selection.focus.character_index, 2);
}

#[test]
fn the_caret_at_the_end_sits_after_the_last_character() {
    let run = gpui::accesskit::NodeId(7);
    let selection = text_selection(run, "torch", 5..5, false);
    assert_eq!(selection.focus.character_index, 5);
    let empty = text_selection(run, "", 0..0, false);
    assert_eq!(empty.focus.character_index, 0);
}

#[test]
fn a_selection_anchors_at_its_start_and_focuses_at_its_end() {
    let run = gpui::accesskit::NodeId(7);
    let selection = text_selection(run, "torch", 1..4, false);
    assert_eq!(selection.anchor.character_index, 1);
    assert_eq!(selection.focus.character_index, 4);
}

#[test]
fn a_reversed_selection_anchors_at_its_end() {
    let run = gpui::accesskit::NodeId(7);
    let selection = text_selection(run, "torch", 1..4, true);
    assert_eq!(selection.anchor.character_index, 4);
    assert_eq!(selection.focus.character_index, 1);
}

#[gpui::test]
fn the_field_exposes_its_placeholder(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.update(cx, |field, cx| field.set_placeholder("Type to search", cx));
    field.read_with(cx, |field, _| {
        assert_eq!(
            field.accessible().placeholder.as_deref(),
            Some("Type to search")
        );
    });
}

#[gpui::test]
fn a_disabled_field_is_exposed_as_disabled(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.read_with(cx, |field, _| assert!(!field.accessible().disabled));
    field.update(cx, |field, cx| field.set_disabled(true, cx));
    field.read_with(cx, |field, _| assert!(field.accessible().disabled));
    let (_, secret, cx) = masked(cx);
    secret.update(cx, |field, cx| field.set_disabled(true, cx));
    secret.read_with(cx, |field, _| assert!(field.accessible().disabled));
}

#[gpui::test]
fn a_field_without_a_placeholder_exposes_none(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.read_with(cx, |field, _| {
        assert_eq!(field.accessible().placeholder, None);
    });
}

#[gpui::test]
fn a_masked_field_exposes_no_placeholder(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    field.update(cx, |field, cx| field.set_placeholder("Password", cx));
    field.read_with(cx, |field, _| {
        assert_eq!(field.accessible().placeholder, None);
    });
}

// =========================================================
// Active option for assistive technology
// =========================================================

fn safari() -> ActiveOption {
    ActiveOption {
        key: "apps/safari".into(),
        label: "Safari, Web browser".into(),
        position: 1,
        size: 12,
    }
}

#[test]
fn the_option_node_is_a_selected_option_with_its_place_in_the_list() {
    let node = option_node(&safari());
    assert_eq!(node.role(), Role::ListBoxOption);
    assert_eq!(node.label(), Some("Safari, Web browser"));
    assert_eq!(node.is_selected(), Some(true));
    assert_eq!(node.position_in_set(), Some(1));
    assert_eq!(node.size_of_set(), Some(12));
}

#[gpui::test]
fn the_field_exposes_the_option_its_owner_moved_to(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
    field.read_with(cx, |field, _| {
        assert_eq!(field.exposed_active_option(), Some(&safari()));
    });
    field.update(cx, |field, cx| field.set_active_option(None, cx));
    field.read_with(cx, |field, _| {
        assert_eq!(field.exposed_active_option(), None);
    });
}

#[gpui::test]
fn a_masked_field_exposes_no_option(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
    field.read_with(cx, |field, _| {
        assert_eq!(field.exposed_active_option(), None);
    });
}

#[gpui::test]
fn setting_the_same_option_again_does_not_redraw(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
    let redraws = Rc::new(RefCell::new(0));
    let counter = redraws.clone();
    let _subscription =
        cx.update(|_, cx| cx.observe(&field, move |_, _| *counter.borrow_mut() += 1));
    field.update(cx, |field, cx| field.set_active_option(Some(safari()), cx));
    assert_eq!(*redraws.borrow(), 0);
    let mut mail = safari();
    mail.key = "apps/mail".into();
    field.update(cx, |field, cx| field.set_active_option(Some(mail), cx));
    assert_eq!(*redraws.borrow(), 1);
}

// =========================================================
// Enter, masking
// =========================================================

/// A window with nothing bound but the field's own keys.
struct Bare {
    field: Entity<TextField>,
}

impl Render for Bare {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(self.field.clone())
    }
}

fn bare(cx: &mut TestAppContext) -> (Entity<TextField>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac)));
    let (bare, cx) = cx.add_window_view(|window, cx| {
        let field = cx.new(|cx| TextField::new("bare", "Name", window, cx));
        window.focus(&field.focus_handle(cx), cx);
        Bare { field }
    });
    let field = bare.read_with(cx, |bare, _| bare.field.clone());
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (field, cx)
}

#[gpui::test]
fn enter_in_a_window_without_handlers_leaves_the_text_alone(cx: &mut TestAppContext) {
    let (field, cx) = bare(cx);
    cx.simulate_input("ab");
    cx.simulate_keystrokes("enter");
    assert_eq!(read(&field, cx), ("ab".into(), 2..2));
    cx.simulate_keystrokes("left enter");
    assert_eq!(read(&field, cx), ("ab".into(), 1..1));
}

#[gpui::test]
fn a_platform_newline_is_no_text(cx: &mut TestAppContext) {
    let (field, cx) = bare(cx);
    field.update_in(cx, |field, window, cx| {
        field.replace_text_in_range(None, "a", window, cx);
        field.replace_text_in_range(None, "\n", window, cx);
        field.replace_text_in_range(None, "\r", window, cx);
    });
    assert_eq!(read(&field, cx).0, "a");
}

/// The launcher focuses its search field while it builds the window,
/// before the field's focus subscription can see a focus change.
#[gpui::test]
fn a_field_focused_while_its_window_is_built_shows_its_caret_at_once(cx: &mut TestAppContext) {
    let (bare, cx) = cx.add_window_view(|window, cx| {
        let field = cx.new(|cx| TextField::new("bare", "Name", window, cx));
        window.focus(&field.focus_handle(cx), cx);
        Bare { field }
    });
    let field = bare.read_with(cx, |bare, _| bare.field.clone());
    cx.run_until_parked();
    assert!(
        field.read_with(cx, |field, _| field.cursor_visible),
        "the focused field's caret is hidden after the first frame"
    );
}

/// Focus given later, once the window is active, still reaches the
/// focus subscription: the blink must not start twice or stop.
#[gpui::test]
fn a_blurred_field_hides_its_caret_and_a_refocus_shows_it(cx: &mut TestAppContext) {
    let (field, cx) = bare(cx);
    assert!(field.read_with(cx, |field, _| field.cursor_visible));
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert!(!field.read_with(cx, |field, _| field.cursor_visible));
    field.update_in(cx, |field, window, cx| {
        window.focus(&field.focus_handle, cx)
    });
    cx.run_until_parked();
    assert!(field.read_with(cx, |field, _| field.cursor_visible));
}

const BULLET: &str = "\u{2022}";

fn masked(cx: &mut TestAppContext) -> (Entity<Host>, Entity<TextField>, &mut VisualTestContext) {
    let (host, field, cx) = host(cx);
    field.update(cx, |field, cx| field.set_masked(true, cx));
    cx.run_until_parked();
    (host, field, cx)
}

fn painted(field: &Entity<TextField>, cx: &mut VisualTestContext) -> Option<String> {
    field.read_with(cx, |field, _| {
        field.last_layout.as_ref().map(|line| line.text.to_string())
    })
}

#[gpui::test]
fn the_owner_can_select_the_whole_text(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    cx.simulate_input("calculator");
    field.update_in(cx, |field, window, cx| {
        field.state.move_to(3);
        field.select_all(window, cx);
    });

    assert_eq!(read(&field, cx), ("calculator".to_string(), 0..10));
    assert!(field.read_with(cx, |field, _| field.state().has_selection()));
}

#[gpui::test]
fn a_masked_field_paints_one_bullet_per_grapheme(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    cx.simulate_input("ae\u{301}x");
    assert_eq!(read(&field, cx).0, "ae\u{301}x", "the text stays real");
    assert_eq!(painted(&field, cx), Some(BULLET.repeat(3)));

    field.update(cx, |field, cx| field.set_masked(false, cx));
    cx.run_until_parked();
    assert_eq!(painted(&field, cx), Some("ae\u{301}x".into()));
}

#[gpui::test]
fn a_masked_field_neither_copies_nor_cuts(cx: &mut TestAppContext) {
    let (host, field, cx) = masked(cx);
    cx.simulate_input("hunter2");
    cx.simulate_keystrokes("cmd-a cmd-c");
    assert_eq!(cx.read_from_clipboard(), None);
    host.read_with(cx, |host, _| {
        assert!(host.copied, "Cmd+C reaches the window")
    });
    cx.simulate_keystrokes("cmd-x");
    assert_eq!(cx.read_from_clipboard(), None);
    assert_eq!(read(&field, cx), ("hunter2".into(), 0..7));

    field.update(cx, |field, cx| field.set_masked(false, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-c");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("hunter2".into())
    );
}

#[gpui::test]
fn a_masked_field_does_not_expose_its_text_to_assistive_technology(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    cx.simulate_input("hunter2");
    field.read_with(cx, |field, _| {
        assert_eq!(
            field.accessible(),
            Accessible::labelled(Role::PasswordInput, "Search")
        );
    });
}

#[gpui::test]
fn masked_positions_map_between_bullets_and_text(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    // "a", "e" with an accent (one grapheme, 3 bytes), "\u{4e2d}" (3 bytes).
    cx.simulate_input("ae\u{301}\u{4e2d}");
    field.update_in(cx, |field, window, cx| {
        // Every grapheme boundary of the text and its bullet position.
        for (text_at, shown_at) in [(0, 0), (1, 3), (4, 6), (7, 9)] {
            assert_eq!(field.shown_offset(text_at), shown_at);
            assert_eq!(field.text_offset(shown_at), text_at);
        }
        // The platform counts UTF-16 units of the text: 1..3 covers the
        // accented grapheme, bytes 1..4.
        field.set_selected_text_range(1..3, window, cx);
    });
    assert_eq!(read(&field, cx).1, 1..4);

    // The candidate window sits at the bullets, which are narrower or
    // wider than the glyphs they hide.
    let (left, right) = field.update_in(cx, |field, window, cx| {
        let bounds = field.last_bounds.expect("the field has painted");
        let line = field.last_layout.clone().expect("the field has painted");
        let mut at = |range| {
            field
                .bounds_for_range(range, bounds, window, cx)
                .expect("the layout shows the current text")
        };
        let first = at(0..1);
        assert_eq!(first.right() - bounds.left(), line.x_for_index(3));
        (first, at(1..3))
    });
    assert_eq!(left.right(), right.left());

    // A click on the second bullet lands after the second grapheme.
    let second = field.read_with(cx, |field, _| {
        let bounds = field.last_bounds.expect("the field has painted");
        let line = field.last_layout.as_ref().expect("the field has painted");
        point(
            bounds.left() + line.x_for_index(6),
            bounds.top() + bounds.size.height / 2.,
        )
    });
    cx.simulate_click(second, Modifiers::none());
    assert_eq!(read(&field, cx).1, 4..4);
}

#[gpui::test]
fn a_word_delete_in_a_masked_field_removes_only_the_selection(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    let mut failures = Vec::new();
    for keys in ["alt-backspace", "alt-delete"] {
        set_text(&field, "foo bar-baz", cx);
        // Selects the "ar" of the text, with text on both sides.
        cx.simulate_keystrokes("cmd-left right right right right right shift-right shift-right");
        cx.simulate_keystrokes(keys);
        let actual = read(&field, cx);
        if actual != ("foo b-baz".to_string(), 5..5) {
            failures.push(format!("{keys:?}: got {actual:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[gpui::test]
fn a_masked_field_treats_its_whole_text_as_one_word(cx: &mut TestAppContext) {
    let (_, field, cx) = masked(cx);
    let mut failures = Vec::new();
    for (keys, text, selection) in [
        ("alt-left", "foo bar-baz", 0..0),
        ("cmd-left alt-right", "foo bar-baz", 11..11),
        ("shift-alt-left", "foo bar-baz", 0..11),
        ("cmd-left shift-alt-right", "foo bar-baz", 0..11),
        ("alt-backspace", "", 0..0),
        ("cmd-left alt-delete", "", 0..0),
        ("ctrl-w", "", 0..0),
        ("left left alt-backspace", "az", 0..0),
    ] {
        set_text(&field, "foo bar-baz", cx);
        cx.simulate_keystrokes(keys);
        let actual = read(&field, cx);
        if actual != (text.to_string(), selection.clone()) {
            failures.push(format!(
                "{keys:?}: expected ({text:?}, {selection:?}), got {actual:?}"
            ));
        }
    }
    // A double click is a select-all, wherever it lands.
    set_text(&field, "foo bar-baz", cx);
    let at = position_of(&field, 5, cx);
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
    });
    let selection = read(&field, cx).1;
    if selection != (0..11) {
        failures.push(format!("double click selected {selection:?}"));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui::test]
fn dropping_the_field_releases_it(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Blank);
    let field = cx.update(|window, cx| cx.new(|cx| TextField::new("f", "Name", window, cx)));
    let weak = field.downgrade();
    drop(field);
    cx.run_until_parked();
    assert!(weak.upgrade().is_none());
}

// =========================================================
// Preview
// =========================================================

/// The field holds "12*7", the owner's query, and the source answers "3+4"
/// for exactly that text, as the launcher's source does for the search the
/// list shows. A text the user changed gets no preview.
fn field_with_preview(cx: &mut TestAppContext) -> (Entity<TextField>, &mut VisualTestContext) {
    let (_, field, cx) = host(cx);
    field.update(cx, |field, _| {
        field.set_preview_source(|text, _, _| (text == "12*7").then(|| "3+4".into()));
    });
    set_text(&field, "12*7", cx);
    (field, cx)
}

fn preview_of(field: &Entity<TextField>, cx: &mut VisualTestContext) -> Option<String> {
    field.update_in(cx, |field, window, cx| {
        field.preview(window, cx).map(|preview| preview.to_string())
    })
}

#[gpui::test]
fn a_preview_is_asked_for_and_leaves_the_text_and_the_events_alone(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    let (events, _subscription) = record(&field, cx);
    cx.run_until_parked();
    assert_eq!(preview_of(&field, cx), Some("3+4".into()));
    assert_eq!(read(&field, cx), ("12*7".into(), 4..4));
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn a_field_without_a_source_has_no_preview(cx: &mut TestAppContext) {
    let (_, field, cx) = host(cx);
    set_text(&field, "12*7", cx);
    assert_eq!(preview_of(&field, cx), None);
}

#[gpui::test]
fn typing_continues_at_the_end_of_the_preview_with_one_change(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    let (events, _subscription) = record(&field, cx);
    cx.simulate_input("+1");
    // Each key is an edit of its own: the first adopts the preview, the
    // second finds the text no longer previewed.
    assert_eq!(read(&field, cx), ("3+4+1".into(), 5..5));
    assert_eq!(events.borrow().len(), 2);
    assert_eq!(preview_of(&field, cx), None);
}

#[gpui::test]
fn the_first_edit_emits_one_change_with_the_edited_text(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    let (events, _subscription) = record(&field, cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(read(&field, cx), ("3+".into(), 2..2));
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed]);
}

#[gpui::test]
fn an_edit_that_changes_nothing_still_adopts_and_says_so(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    let (events, _subscription) = record(&field, cx);
    // Delete at the end of the text removes nothing, but the field's text
    // went from the owner's query to the preview.
    cx.simulate_keystrokes("delete");
    assert_eq!(read(&field, cx), ("3+4".into(), 3..3));
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed]);
}

#[gpui::test]
fn pasting_adopts_the_preview_first(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("9".into()));
    cx.simulate_keystrokes("cmd-v");
    assert_eq!(read(&field, cx), ("3+49".into(), 4..4));
}

#[gpui::test]
fn a_cursor_move_adopts_the_preview_silently(cx: &mut TestAppContext) {
    for (keys, selection) in [
        ("left", 2..2),
        ("home", 0..0),
        ("end", 3..3),
        ("cmd-left", 0..0),
        ("shift-left", 2..3),
    ] {
        let (field, cx) = field_with_preview(cx);
        let (events, _subscription) = record(&field, cx);
        cx.simulate_keystrokes(keys);
        assert_eq!(
            read(&field, cx),
            ("3+4".into(), selection),
            "after {keys:?}"
        );
        assert!(events.borrow().is_empty(), "{keys:?} emitted {events:?}");
        assert_eq!(preview_of(&field, cx), None, "{keys:?} left a preview");
    }
}

#[gpui::test]
fn the_first_edit_after_a_silent_adoption_emits_one_change(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    cx.simulate_keystrokes("left");
    let (events, _subscription) = record(&field, cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(read(&field, cx), ("34".into(), 1..1));
    assert_eq!(*events.borrow(), [TextFieldEvent::Changed]);
}

#[gpui::test]
fn select_all_does_nothing_while_a_preview_shows(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    let (events, _subscription) = record(&field, cx);
    cx.simulate_keystrokes("cmd-a");
    assert_eq!(read(&field, cx), ("12*7".into(), 4..4));
    assert!(events.borrow().is_empty());
    assert_eq!(preview_of(&field, cx), Some("3+4".into()));
}

#[gpui::test]
fn a_click_does_nothing_while_a_preview_shows_and_works_after_an_adoption(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    cx.run_until_parked();
    let at_0 = position_of(&field, 0, cx);
    cx.simulate_click(at_0, Modifiers::none());
    assert_eq!(read(&field, cx), ("12*7".into(), 4..4));
    assert_eq!(preview_of(&field, cx), Some("3+4".into()));

    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let at_1 = position_of(&field, 1, cx);
    cx.simulate_click(at_1, Modifiers::none());
    assert_eq!(read(&field, cx), ("3+4".into(), 1..1));
}

#[gpui::test]
fn a_move_on_a_field_that_shows_no_preview_adopts_nothing(cx: &mut TestAppContext) {
    let (field, cx) = field_with_preview(cx);
    set_text(&field, "plain", cx);
    cx.simulate_keystrokes("left");
    assert_eq!(read(&field, cx), ("plain".into(), 4..4));
}
