// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{ClipboardItem, TestAppContext, VisualTestContext};

use super::*;
use crate::controls::testing::{click_selector, focus_first_tab_stop, press, target};
use crate::test_support::probe;

fn copy_button(id: &'static str) -> CopyButton {
    CopyButton::new(id, "ssh-ed25519 AAAA", "Copy", "Copied")
}

fn shows_copied(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("copy-copied").is_some()
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn a_click_copies_the_text_and_shows_copied(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key")));
    assert!(!shows_copied(cx));
    click_selector(cx, "copy-idle");
    assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
    assert!(shows_copied(cx));
}

fn shows_glyph(cx: &mut VisualTestContext, path: &'static str) -> bool {
    cx.debug_bounds(path).is_some()
}

#[gpui::test]
fn the_label_follows_a_clipboard_that_turns_into_a_check_mark_while_copied(
    cx: &mut TestAppContext,
) {
    const CLIPBOARD: &str = "heroicons/clipboard-document.svg";
    const CHECK: &str = "heroicons/check.svg";
    let (_, cx) = probe(cx, || target(copy_button("key")));
    assert!(shows_glyph(cx, CLIPBOARD));
    assert!(!shows_glyph(cx, CHECK));
    click_selector(cx, "copy-idle");
    assert!(shows_glyph(cx, CHECK));
    assert!(!shows_glyph(cx, CLIPBOARD));
    cx.executor().advance_clock(COPIED_DURATION);
    cx.run_until_parked();
    assert!(shows_glyph(cx, CLIPBOARD), "the clipboard returns");
}

#[gpui::test]
fn enter_and_space_copy_too(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key")));
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("other".into())));
    press(cx, "space");
    assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
}

#[gpui::test]
fn copied_ends_after_the_delay(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key")));
    click_selector(cx, "copy-idle");
    cx.executor()
        .advance_clock(COPIED_DURATION - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(shows_copied(cx));
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(!shows_copied(cx));
}

#[gpui::test]
fn a_second_copy_restarts_the_delay(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key")));
    click_selector(cx, "copy-idle");
    cx.executor().advance_clock(COPIED_DURATION / 2);
    click_selector(cx, "copy-copied");
    cx.executor()
        .advance_clock(COPIED_DURATION / 2 + Duration::from_millis(1));
    cx.run_until_parked();
    assert!(
        shows_copied(cx),
        "the first timer must not end the second copy"
    );
    cx.executor().advance_clock(COPIED_DURATION / 2);
    cx.run_until_parked();
    assert!(!shows_copied(cx));
}

#[gpui::test]
fn a_disabled_button_copies_nothing(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key").disabled(true)));
    click_selector(cx, "copy-idle");
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(clipboard(cx), None);
    assert!(!shows_copied(cx));
}

#[gpui::test]
fn copied_survives_a_redraw_and_ends_with_a_changed_id(cx: &mut TestAppContext) {
    let id = Rc::new(Cell::new("first"));
    let (_, cx) = probe(cx, {
        let id = id.clone();
        move || target(copy_button(id.get()))
    });
    click_selector(cx, "copy-idle");
    redraw(cx);
    assert!(shows_copied(cx), "the state outlives frames");
    id.set("second");
    redraw(cx);
    assert!(!shows_copied(cx), "a new id starts without a confirmation");
}

#[gpui::test]
fn both_states_take_the_height_of_the_button(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(copy_button("key")));
    let idle = cx.debug_bounds("target").expect("laid out").size.height;
    assert_eq!(
        f32::from(idle),
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
    click_selector(cx, "copy-idle");
    let copied = cx.debug_bounds("target").expect("laid out").size.height;
    assert_eq!(
        f32::from(copied),
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
}

// ---- the icon form ----

#[test]
fn the_glyph_of_an_icon_button_is_16_points() {
    let metrics = crate::theme::Metrics::standard();
    for name in ["clipboard-document", "check"] {
        let side = glyph(name, Color::TextMuted).side(&metrics);
        assert_eq!(f32::from(side), 16.0, "{name}");
    }
}

fn icon_button(id: &'static str) -> CopyButton {
    copy_button(id).icon()
}

#[gpui::test]
fn an_icon_button_is_a_square_that_keeps_its_size_when_copied(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(icon_button("key")));
    let idle = cx.debug_bounds("target").expect("laid out").size;
    assert_eq!(
        f32::from(idle.width),
        f32::from(crate::theme::Metrics::standard().control_sm),
        "a square"
    );
    assert_eq!(
        f32::from(idle.height),
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
    click_selector(cx, "copy-idle");
    let copied = cx.debug_bounds("target").expect("laid out").size;
    assert_eq!(copied, idle);
}

#[gpui::test]
fn clicking_an_icon_button_copies_and_shows_copied(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(icon_button("key")));
    assert!(!shows_copied(cx));
    click_selector(cx, "copy-idle");
    assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
    assert!(shows_copied(cx));
    cx.executor().advance_clock(COPIED_DURATION);
    cx.run_until_parked();
    assert!(!shows_copied(cx), "the check mark goes after the delay");
}

#[gpui::test]
fn enter_presses_an_icon_button(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(icon_button("key")));
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
}

#[gpui::test]
fn a_disabled_icon_button_copies_nothing(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(icon_button("key").disabled(true)));
    click_selector(cx, "copy-idle");
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(clipboard(cx), None);
    assert!(!shows_copied(cx));
}
