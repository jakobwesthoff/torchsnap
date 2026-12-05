// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, stat row, window
//! chrome.

pub mod banner;
pub mod card;
pub mod hint_bar;
pub mod row;
pub mod row_note;
mod search_row;
pub mod section;
mod selectable;
pub mod sidebar;
pub mod stat_row;
pub mod window_chrome;

pub use card::Card;
pub use hint_bar::{HintBar, HintItem};
pub use search_row::SearchRow;
pub use selectable::selectable;

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, InteractiveElement, KeyDownEvent, Stateful, StatefulInteractiveElement,
    Styled, Window, div,
};

use crate::actions::focus_ring;

/// A callback a component runs on activation. It sits in an `Rc` so a
/// component can hand it to several event listeners.
pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether a key press activates the focused control: Enter or Space,
/// with no modifier held, as a click does.
pub(crate) fn is_activation(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "enter" | "space")
}

/// A clickable element that is a tab stop, shows the focus ring when
/// focused from the keyboard and runs `handler` on a click, Enter or
/// Space.
pub(crate) fn tab_stop_button(
    id: impl Into<ElementId>,
    handler: Handler,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_stop(true)
        .focusable()
        .cursor_pointer()
        .focus_visible(|style| focus_ring(style, cx))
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
        fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
            tab_stop_button("stop", self.0, cx).child("Stop")
        }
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
