// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::{
    Button, Checkbox, FilterPill, SegmentOption, SegmentedControl, Select, Slider, Switch,
};
use crate::a11y::Accessible;
use crate::traits::Disableable;

/// The `Accessible` of each control that holds one, before and after
/// `disabled(true)`. `interactive` and the controls' own render paths
/// read the state from there.
fn states() -> Vec<(&'static str, Accessible, Accessible)> {
    let options = || vec![SegmentOption::new("tree", "Tree")];
    vec![
        (
            "button",
            Button::new("b", "Save").accessible().clone(),
            Button::new("b", "Save").disabled(true).accessible().clone(),
        ),
        (
            "checkbox",
            Checkbox::new("c", false, "Warnings").accessible().clone(),
            Checkbox::new("c", false, "Warnings")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "filter pill",
            FilterPill::new("p", "Errors", false).accessible().clone(),
            FilterPill::new("p", "Errors", false)
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "segmented control",
            SegmentedControl::new("s", "View", options(), "tree")
                .accessible()
                .clone(),
            SegmentedControl::new("s", "View", options(), "tree")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "select",
            Select::new("l", "Level", Vec::new(), None)
                .accessible()
                .clone(),
            Select::new("l", "Level", Vec::new(), None)
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "slider",
            Slider::new("v", 1.0, 0.0, 2.0, "Volume")
                .accessible()
                .clone(),
            Slider::new("v", 1.0, 0.0, 2.0, "Volume")
                .disabled(true)
                .accessible()
                .clone(),
        ),
        (
            "switch",
            Switch::new("w", false, "Enabled").accessible().clone(),
            Switch::new("w", false, "Enabled")
                .disabled(true)
                .accessible()
                .clone(),
        ),
    ]
}

#[test]
fn every_control_with_an_accessible_keeps_its_disabled_state_in_it() {
    for (name, enabled, disabled) in states() {
        assert!(!enabled.disabled, "{name} starts enabled");
        assert!(disabled.disabled, "{name} is disabled after disabled(true)");
        assert!(disabled.writes_node_flags(), "{name} writes its node flag");
        assert_eq!(
            Accessible {
                disabled: false,
                ..disabled
            },
            enabled,
            "{name} changes nothing else"
        );
    }
}

// =========================================================
// The tab stop of a clickable element
// =========================================================

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, Keystroke, ParentElement,
    RenderOnce, TestAppContext, Window, div,
};

use super::{Handler, Ring, interactive, is_activation, stop_activation_keys};
use crate::a11y::Role;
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

/// Gives a test the `App` that `interactive` reads the theme from.
#[derive(IntoElement)]
struct Stop(Handler);

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = Ring::kept("stop-focus", 6., window, cx);
        interactive(
            div().id(ElementId::from("stop")),
            Accessible::labelled(Role::Button, "Stop"),
            Some(self.0),
            ring,
            cx,
        )
        .child("Stop")
    }
}

#[gpui::test]
fn the_ring_of_an_interactive_element_stands_off_it_with_grown_corners(cx: &mut TestAppContext) {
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

/// An element that is a tab stop under a parent that counts the Enter key
/// downs that reach it. `stopping` opts the element into
/// [`stop_activation_keys`].
#[derive(IntoElement)]
struct UnderParent {
    stopping: bool,
    parent_enters: Count,
    clicks: Count,
}

impl RenderOnce for UnderParent {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = Ring::kept("under-focus", 6., window, cx);
        let clicks = self.clicks;
        let handler: Handler = Rc::new(move |_, _| clicks.bump());
        let stop = interactive(
            div().id(ElementId::from("under")),
            Accessible::labelled(Role::Button, "Under"),
            Some(handler),
            ring,
            cx,
        );
        let stop = if self.stopping {
            stop_activation_keys(stop)
        } else {
            stop
        };
        let parent_enters = self.parent_enters;
        div()
            .on_key_down(move |event, _, _| {
                if event.keystroke.key == "enter" {
                    parent_enters.bump();
                }
            })
            .child(stop.child("Under"))
    }
}

fn press_enter_under_a_parent(cx: &mut TestAppContext, stopping: bool) -> (usize, usize) {
    let (parent_enters, clicks) = (Count::default(), Count::default());
    let (_, cx) = probe(cx, {
        let (parent_enters, clicks) = (parent_enters.clone(), clicks.clone());
        move || {
            target(UnderParent {
                stopping,
                parent_enters: parent_enters.clone(),
                clicks: clicks.clone(),
            })
        }
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    (parent_enters.get(), clicks.get())
}

#[gpui::test]
fn an_element_that_stops_activation_keys_hides_enter_from_its_parent(cx: &mut TestAppContext) {
    let (parent_enters, clicks) = press_enter_under_a_parent(cx, true);
    assert_eq!(parent_enters, 0, "the parent saw the key down");
    assert_eq!(clicks, 1, "the element did not activate");
}

#[gpui::test]
fn a_plain_interactive_element_lets_its_parents_enter_handler_run(cx: &mut TestAppContext) {
    let (parent_enters, clicks) = press_enter_under_a_parent(cx, false);
    assert_eq!(parent_enters, 1, "the parent did not see the key down");
    assert_eq!(clicks, 1, "the element did not activate");
}
