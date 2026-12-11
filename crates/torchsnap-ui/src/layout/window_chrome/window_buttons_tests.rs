// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, ParentElement, Styled, TestAppContext, div, px};

use super::*;
use crate::layout::window_chrome::{Chrome, WindowChrome};
use crate::test_support::probe;

use WindowButton::{Close, Maximize, Minimize};

fn layout(left: [Option<WindowButton>; 3], right: [Option<WindowButton>; 3]) -> WindowButtonLayout {
    WindowButtonLayout { left, right }
}

#[test]
fn the_buttons_keep_the_desktops_sides_and_order() {
    // GNOME's `close,minimize:maximize`.
    let split = layout(
        [Some(Close), Some(Minimize), None],
        [Some(Maximize), None, None],
    );
    assert_eq!(
        sides(&split, &WindowControls::default(), true),
        (vec![Close, Minimize], vec![Maximize])
    );
}

#[test]
fn a_button_the_desktop_does_not_offer_is_left_out() {
    let all_right = layout([None; 3], [Some(Minimize), Some(Maximize), Some(Close)]);
    let controls = WindowControls {
        minimize: false,
        maximize: false,
        ..WindowControls::default()
    };
    assert_eq!(sides(&all_right, &controls, true), (vec![], vec![Close]));
}

#[test]
fn a_window_that_may_not_close_has_no_close_button() {
    let all_right = layout([None; 3], [Some(Minimize), Some(Maximize), Some(Close)]);
    assert_eq!(
        sides(&all_right, &WindowControls::default(), false),
        (vec![], vec![Minimize, Maximize])
    );
}

fn draws_the_restore_arrows(cx: &mut TestAppContext, maximized: bool) -> bool {
    let (_, cx) = probe(cx, move || {
        div()
            .h(px(200.))
            .child(WindowChrome::new().title("Console").chrome(Chrome::Client {
                tiling: gpui::Tiling::tiled(),
                layout: layout([None; 3], [Some(Maximize), None, None]),
                controls: WindowControls::default(),
                maximized,
            }))
            .into_any_element()
    });
    cx.debug_bounds("heroicons/arrows-pointing-in.svg")
        .is_some()
}

/// A maximized window's button restores it and shows the arrows that
/// point in.
#[gpui::test]
fn the_maximize_button_of_a_maximized_window_restores(cx: &mut TestAppContext) {
    assert!(!draws_the_restore_arrows(cx, false));
    assert!(draws_the_restore_arrows(cx, true));
}

#[test]
fn the_buttons_are_labelled_for_assistive_technology() {
    assert_eq!(face(Close, false).1, "Close");
    assert_eq!(face(Minimize, false).1, "Minimize");
    assert_eq!(face(Maximize, false), ("arrows-pointing-out", "Maximize"));
    assert_eq!(face(Maximize, true), ("arrows-pointing-in", "Restore"));
}
