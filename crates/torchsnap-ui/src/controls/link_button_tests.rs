// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{Count, click, focus_first_tab_stop, press, ring_pixels, target};
use crate::test_support::probe;

fn counted(count: &Count) -> LinkButton {
    let count = count.clone();
    LinkButton::new("docs", "Download page").on_click(move |_, _| count.bump())
}

#[test]
fn a_link_is_a_link_named_by_its_text() {
    let link = LinkButton::new("docs", "Download page");

    assert_eq!(link.accessible().role, Role::Link);
    assert_eq!(link.accessible().label.as_deref(), Some("Download page"));
}

#[gpui::test]
fn a_click_runs_the_handler_once(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || target(counted(&count))
    });

    click(cx);

    assert_eq!(count.get(), 1);
}

#[gpui::test]
fn enter_and_space_run_the_handler_on_the_focused_link(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || target(counted(&count))
    });

    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");

    assert_eq!(count.get(), 2);
}

#[test]
fn the_link_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || LinkButton::new("docs", "Download page").into_any_element(),
        1,
    );

    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}
