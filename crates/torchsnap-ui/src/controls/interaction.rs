// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What every interactive control shares: the tab stop, the focus ring,
//! the pointer cursor, the click handler, and the look of a disabled
//! control. GPUI turns Enter and Space on a focused element into the same
//! click event the mouse makes, so one handler serves both.

use std::rc::Rc;

use gpui::{
    App, Canvas, Div, ElementId, FocusHandle, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, Window,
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
mod tests {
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
}
