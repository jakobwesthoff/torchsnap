// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SegmentedControl`: a row of mutually exclusive options.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::roving::{self, Arrows};
use crate::theme;
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};
use crate::focus_ring::RingGroup;

type ChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// One choice: the value that is reported and the text shown for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentOption {
    pub value: SharedString,
    pub label: SharedString,
    /// The name assistive technology reads in place of `label`, for a
    /// segment whose short text needs its longer meaning. It should begin
    /// with `label`, so a person who says what they see finds it.
    pub aria_label: Option<SharedString>,
}

impl SegmentOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            aria_label: None,
        }
    }

    #[must_use]
    pub fn aria_label(mut self, aria_label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(aria_label.into());
        self
    }
}

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    options: Vec<SegmentOption>,
    selected: SharedString,
    accessible: Accessible,
    on_change: Option<ChangeHandler>,
}

impl SegmentedControl {
    /// The track's height: a segment plus the track's padding.
    pub const HEIGHT: f32 = 28.0;
    const SEGMENT_HEIGHT: f32 = 24.0;

    /// A control choosing between `options`, showing the one whose value
    /// is `selected`. The group has no text of its own, so `aria_label`
    /// names it. Meant for up to four options.
    pub fn new(
        id: impl Into<ElementId>,
        aria_label: impl Into<SharedString>,
        options: Vec<SegmentOption>,
        selected: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            options,
            selected: selected.into(),
            accessible: Accessible::labelled(Role::RadioGroup, aria_label),
            on_change: None,
        }
    }

    /// Receives the value of a segment the person chose. Choosing the
    /// shown segment reports nothing.
    #[must_use]
    pub fn on_change(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// A segment is one radio button of the group, named by its accessible
/// label or else its text. The chosen one is on: a radio button's state
/// is its toggled state, not `selected`.
fn segment_accessible(option: &SegmentOption, chosen: bool, disabled: bool) -> Accessible {
    let name = option
        .aria_label
        .clone()
        .unwrap_or_else(|| option.label.clone());
    Accessible::labelled(Role::RadioButton, name)
        .toggled(chosen)
        .disabled(disabled)
}

/// The corner radius of a segment, which its focus ring follows.
const SEGMENT_RADIUS: f32 = 6.0;

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let SegmentedControl {
            id,
            options,
            selected,
            accessible,
            on_change,
        } = self;
        let disabled = accessible.disabled;

        // The group is one tab stop, on the shown segment (the first one
        // if none is shown). The arrow keys move focus to a neighbour and
        // choose it, as in a native radio group.
        let shown = options
            .iter()
            .position(|option| option.value == selected)
            .unwrap_or(0);
        let handles = roving::handles((id.clone(), "focus"), options.len(), window, cx);
        let values: Rc<Vec<SharedString>> =
            Rc::new(options.iter().map(|option| option.value.clone()).collect());

        // The segments are 2 px apart, closer than a ring reaches, so the
        // track draws the ring of the focused one over its neighbours.
        let ring_group = RingGroup::new();
        let segments: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(index, option)| {
                let is_selected = option.value == selected;
                // Choosing the shown segment has nothing to report.
                let handler: Option<Handler> = match (&on_change, is_selected) {
                    (Some(on_change), false) => {
                        let on_change = on_change.clone();
                        let value = option.value.clone();
                        Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                            on_change(&value, window, cx)
                        }))
                    }
                    _ => None,
                };
                let segment = div()
                    .id((id.clone(), format!("segment-{index}")))
                    .debug_selector(move || format!("segment-{index}"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(Self::SEGMENT_HEIGHT))
                    .px(px(10.))
                    .rounded(px(SEGMENT_RADIUS))
                    .text_scale(TextSize::Md, &crate::theme::metrics(cx))
                    .whitespace_nowrap();
                let segment_accessible = segment_accessible(&option, is_selected, disabled);
                let segment = segment.child(option.label);
                let segment = if is_selected {
                    segment
                        .bg(palette.surface)
                        .text_color(palette.text_primary)
                        .shadow_sm()
                } else {
                    let hover = palette.text_primary;
                    segment
                        .text_color(palette.text_secondary)
                        .hover(move |style| style.text_color(hover))
                };
                let ring = Ring::new(
                    handles[index].clone().tab_stop(index == shown),
                    SEGMENT_RADIUS,
                )
                .in_group(&ring_group, index);
                if disabled {
                    return interactive(segment, segment_accessible, None, ring, cx);
                }
                let keys = (handles.clone(), values.clone(), on_change.clone());
                interactive(segment, segment_accessible, handler, ring, cx).on_key_down(
                    move |event: &KeyDownEvent, window, cx| {
                        let (handles, values, on_change) = &keys;
                        let Some(next) = roving::target(
                            &event.keystroke.key,
                            &event.keystroke.modifiers,
                            index,
                            handles.len(),
                            Arrows::Any,
                        ) else {
                            return;
                        };
                        cx.stop_propagation();
                        handles[next].focus(window, cx);
                        if let (Some(on_change), true) = (on_change, next != shown) {
                            on_change(&values[next], window, cx);
                        }
                    },
                )
            })
            .collect();

        let track = div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(Self::HEIGHT))
            .p(px(2.))
            .rounded(px(8.))
            .bg(palette.surface_active)
            .children(segments)
            .child(ring_group.ring(cx));
        accessible.apply(track)
    }
}

/// A disabled control takes no focus and reports no change.
impl Disableable for SegmentedControl {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "segmented_control_tests.rs"]
mod tests;
