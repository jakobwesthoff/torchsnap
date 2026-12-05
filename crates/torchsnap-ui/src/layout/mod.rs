// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout components: sidebar, section, row, banner, stat row, window
//! chrome.

pub mod banner;
pub mod row;
pub mod section;
pub mod sidebar;
pub mod stat_row;
pub mod window_chrome;

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, InteractiveElement, KeyDownEvent, Stateful, StatefulInteractiveElement,
    Styled, Window, div, px, transparent_black,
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
///
/// The 2 px border is always there, transparent until the ring paints it,
/// so focusing never moves the content.
pub(crate) fn tab_stop_button(
    id: impl Into<ElementId>,
    handler: Handler,
    cx: &App,
) -> Stateful<Div> {
    let on_key = handler.clone();
    div()
        .id(id)
        .tab_stop(true)
        .focusable()
        .cursor_pointer()
        .border(px(2.))
        .border_color(transparent_black())
        .focus_visible(|style| focus_ring(style, cx))
        .on_click(move |_, window, cx| handler(window, cx))
        .on_key_down(move |event, window, cx| {
            if is_activation(event) {
                cx.stop_propagation();
                on_key(window, cx);
            }
        })
}

#[cfg(test)]
mod tests {
    use gpui::Keystroke;

    use super::*;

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
}
