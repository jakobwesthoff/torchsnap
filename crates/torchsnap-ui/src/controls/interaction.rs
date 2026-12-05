// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every interactive control shares: the tab stop, the focus ring,
//! the pointer cursor, the click handler, and the look of a disabled
//! control. GPUI turns Enter and Space on a focused element into the same
//! click event the mouse makes, so one handler serves both.

use std::rc::Rc;

use gpui::{App, Div, InteractiveElement, Stateful, StatefulInteractiveElement, Styled, Window};

use crate::actions::focus_ring;

/// The callback of a control that reports an activation without a value.
pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// How much of a disabled control shows (`opacity-40` of the web build).
pub(crate) const DISABLED_OPACITY: f32 = 0.4;

/// Makes `element` a tab stop that runs `on_activate` on a click, Enter
/// or Space. A disabled element is neither focusable nor clickable, so no
/// handler can fire.
pub(crate) fn interactive(
    element: Stateful<Div>,
    disabled: bool,
    on_activate: Option<Handler>,
    cx: &App,
) -> Stateful<Div> {
    if disabled {
        return element.opacity(DISABLED_OPACITY).cursor_not_allowed();
    }
    let element = element
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .focus_visible(|style| focus_ring(style, cx));
    match on_activate {
        Some(handler) => element.on_click(move |_, window, cx| handler(window, cx)),
        None => element,
    }
}
