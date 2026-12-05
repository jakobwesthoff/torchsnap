// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{IntoElement, Keystroke, ParentElement, RenderOnce, TestAppContext};

use super::*;
use crate::controls::testing::{Count, focus_first_tab_stop, press, target};
use crate::test_support::probe;

fn key_down(keystroke: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke::parse(keystroke).expect("a valid keystroke"),
        is_held: false,
        prefer_character_input: false,
    }
}

#[test]
fn enter_and_space_activate() {
    assert!(is_activation(&key_down("enter")));
    assert!(is_activation(&key_down("space")));
}

#[test]
fn other_keys_and_chords_do_not_activate() {
    for keystroke in [
        "a",
        "tab",
        "escape",
        "cmd-enter",
        "shift-space",
        "ctrl-space",
    ] {
        assert!(!is_activation(&key_down(keystroke)), "{keystroke}");
    }
}

/// Gives a test the `App` that `tab_stop_button` reads the theme from.
#[derive(IntoElement)]
struct Stop(Handler);

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = Ring::kept("stop-focus", 6., window, cx);
        tab_stop_button("stop", self.0, ring, cx).child("Stop")
    }
}

#[gpui::test]
fn the_ring_of_a_tab_stop_button_stands_off_it_with_grown_corners(cx: &mut TestAppContext) {
    use crate::controls::testing::ring_quad;
    use crate::focus_ring::REACH;

    let (_, cx) = probe(cx, || target(Stop(Rc::new(|_, _| {}))));
    let button = cx.debug_bounds("target").expect("laid out");
    assert!(ring_quad(cx).is_none(), "no ring before the focus");
    focus_first_tab_stop(cx);
    let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
    let reach = gpui::px(REACH);
    assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
    assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
    assert_eq!(radius, 6. + REACH);
}

#[gpui::test]
fn a_real_press_runs_the_handler_once(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            target(Stop(Rc::new(move |_, _| count.bump())))
        }
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert_eq!(count.get(), 1, "Enter");
    press(cx, "space");
    assert_eq!(count.get(), 2, "Space");
}
