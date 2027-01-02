// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What assistive technology hears.

use super::support::*;
use crate::windows::launcher::Launcher;
use gpui::{Entity, TestAppContext, VisualTestContext};

// =========================================================
// What assistive technology hears
// =========================================================

#[gpui::test]
fn the_field_names_the_selected_row_with_its_place(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(active(&launcher, cx).as_deref(), Some("4 (1/4)"));
    press(cx, "down");
    assert_eq!(active(&launcher, cx).as_deref(), Some("apple (2/4)"));
}

#[gpui::test]
fn the_snapshot_names_the_view_that_shows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    let snapshot = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| launcher.snapshot_with(true, true, cx))
    };
    assert_eq!(snapshot(&launcher, cx).gadget_view, None);

    type_query(&launcher, "=2", cx);
    let shown = snapshot(&launcher, cx).gadget_view.expect("the view shows");
    assert_eq!(
        (shown.gadget_id.as_str(), shown.view.as_str(), shown.title),
        ("calculator", "calc", None)
    );

    type_query(&launcher, "2", cx);
    assert_eq!(snapshot(&launcher, cx).gadget_view, None);
}

#[gpui::test]
fn a_cell_is_spoken_with_its_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 60, cx);
    press(cx, "down right right right");

    assert_eq!(
        active(&launcher, cx),
        Some(format!(
            "e{}, row 2, column 4 ({}/60)",
            columns + 3,
            columns + 4
        ))
    );
}
