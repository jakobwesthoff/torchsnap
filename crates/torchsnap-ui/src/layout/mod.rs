// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, stat row, empty
//! state, split pane, detail pane, window chrome.

pub mod banner;
pub mod card;
pub mod detail_pane;
pub mod empty_state;
pub mod hint_bar;
pub mod row;
pub mod row_note;
mod search_row;
pub mod section;
mod selectable;
pub mod sidebar;
pub mod split_pane;
pub mod stat_row;
pub mod window_chrome;

pub use card::Card;
pub use detail_pane::DetailPane;
pub use empty_state::EmptyState;
pub use hint_bar::{HintBar, HintItem};
pub use search_row::SearchRow;
pub use selectable::selectable;
pub use split_pane::{SplitPane, SplitShare};

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, InteractiveElement, KeyDownEvent, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, Window, div,
};

use crate::controls::Ring;

/// A callback a component runs on activation. It sits in an `Rc` so a
/// component can hand it to several event listeners.
pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether a key press activates the focused control: Enter or Space,
/// with no modifier held, as a click does.
pub(crate) fn is_activation(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "enter" | "space")
}

/// A clickable element that is a tab stop, shows the focus ring `ring`
/// describes when focused from the keyboard and runs `handler` on a click,
/// Enter or Space.
pub(crate) fn tab_stop_button(
    id: impl Into<ElementId>,
    handler: Handler,
    ring: Ring,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .track_focus(&ring.handle)
        .focusable()
        .cursor_pointer()
        .child(ring.element(cx))
        // GPUI turns Enter or Space into a click on the key up, so the
        // key down only has to keep ancestors from reacting to the same
        // press. Running the handler here too would run it twice.
        .on_click(move |_, window, cx| handler(window, cx))
        .on_key_down(|event, _, cx| {
            if is_activation(event) {
                cx.stop_propagation();
            }
        })
}

#[cfg(test)]
mod tests {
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
}
