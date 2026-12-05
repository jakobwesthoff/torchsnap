// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every interactive control shares: the tab stop, the focus ring,
//! the pointer cursor, the click handler, and the look of a disabled
//! control. GPUI turns Enter and Space on a focused element into the same
//! click event the mouse makes, so one handler serves both.

use std::rc::Rc;

use gpui::{
    App, Canvas, Div, ElementId, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Stateful, StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::Accessible;
use crate::focus_ring::{Placement, RingGroup, focus_ring};

/// The callback of a control that reports an activation without a value.
pub(crate) type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// How much of a disabled control shows (`opacity-40` of the web build).
pub(crate) const DISABLED_OPACITY: f32 = 0.4;

/// The focus handle and corner radius a control gives [`interactive`] for
/// its focus ring.
pub(crate) struct Ring {
    /// The handle the control's element tracks. It carries the control's
    /// tab-stop setting.
    pub handle: FocusHandle,
    /// The corner radius of the control, which the ring follows.
    pub radius: f32,
    /// Where the ring sits relative to the element that carries it.
    pub placement: Placement,
    /// The group that draws the ring, with this control's index in it.
    group: Option<(RingGroup, usize)>,
}

impl Ring {
    pub(crate) fn new(handle: FocusHandle, radius: f32) -> Self {
        Self {
            handle,
            radius,
            placement: Placement::OUTSIDE,
            group: None,
        }
    }

    /// The ring of a control that keeps its own tab-stop handle in window
    /// state under `key`.
    pub(crate) fn kept(
        key: impl Into<ElementId>,
        radius: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let handle = window
            .use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true))
            .read(cx)
            .clone();
        Self::new(handle, radius)
    }

    /// The ring of a control whose own border, `width` wide, is part of
    /// the element that carries the ring.
    pub(crate) fn bordered(mut self, width: f32) -> Self {
        self.placement = Placement::bordered(width);
        self
    }

    /// Leaves the drawing of the ring to `group`, whose container draws it
    /// over the neighbours of this control.
    pub(crate) fn in_group(mut self, group: &RingGroup, index: usize) -> Self {
        self.group = Some((group.clone(), index));
        self
    }

    /// The child of the control that draws the ring, or reports the
    /// control's bounds to the group that does.
    pub(crate) fn element(&self, cx: &App) -> Canvas<()> {
        match &self.group {
            Some((group, index)) => group.member(*index, &self.handle, self.radius, self.placement),
            None => focus_ring(&self.handle, self.radius, self.placement, cx),
        }
    }
}

/// Whether a key press activates the focused control: Enter or Space,
/// with no modifier held, as a click does.
pub(crate) fn is_activation(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "enter" | "space")
}

/// Keeps Enter and Space from reaching the ancestors of `element` while it
/// has focus. GPUI turns the press into a click on the key up, so the key
/// down only has to keep ancestors from reacting to the same press;
/// running the handler here too would run it twice. A control opts in
/// when an ancestor of it binds Enter or Space.
pub(crate) fn stop_activation_keys(element: Stateful<Div>) -> Stateful<Div> {
    element.on_key_down(|event, _, cx| {
        if is_activation(event) {
            cx.stop_propagation();
        }
    })
}

/// Describes `element` to assistive technology as `accessible` and makes
/// it a tab stop that runs `on_activate` on a click, Enter or Space, and
/// that shows the focus ring `ring` describes. A disabled element
/// (`accessible.disabled`) is neither focusable nor clickable, so no
/// handler can fire.
pub(crate) fn interactive(
    element: Stateful<Div>,
    accessible: Accessible,
    on_activate: Option<Handler>,
    ring: Ring,
    cx: &App,
) -> Stateful<Div> {
    let element = accessible.apply(element);
    if accessible.disabled {
        return element.opacity(DISABLED_OPACITY).cursor_not_allowed();
    }
    let element = element
        .track_focus(&ring.handle)
        .focusable()
        .cursor_pointer()
        .child(ring.element(cx));
    match on_activate {
        Some(handler) => element.on_click(move |_, window, cx| handler(window, cx)),
        None => element,
    }
}

#[cfg(test)]
#[path = "interaction_tests.rs"]
mod tests;
