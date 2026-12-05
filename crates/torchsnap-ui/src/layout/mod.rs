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
pub mod permission_list;
pub mod row;
pub mod row_note;
mod search_row;
pub mod section;
mod selectable;
pub mod sidebar;
pub mod split_pane;
pub mod stat_row;
pub mod switch_row;
pub mod window_chrome;

pub use card::Card;
pub use detail_pane::DetailPane;
pub use empty_state::EmptyState;
pub use hint_bar::{HintBar, HintItem};
pub use search_row::SearchRow;
pub use selectable::selectable;
pub use split_pane::{SplitPane, SplitShare};
pub use switch_row::SwitchRow;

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
mod tests;
