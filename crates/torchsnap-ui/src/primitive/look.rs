// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Looks that depend on the state of the nearest actionable: the base look
//! with a deviation per state. Selected, focused and disabled come from
//! the owner through the context; hover and pressed come from GPUI's
//! pointer tracking through the actionable's group.

use gpui::{
    Div, InteractiveElement, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, div,
};
use torchsnap_ui_kit::Edges;
use torchsnap_ui_kit::tokens::{Look, States, Style, Tone};

use super::{ActionableState, Context, style};
use crate::theme::Theme;

/// The base value and, for each state the context is in, its replacement.
/// Disabled goes before focused and focused before selected.
pub(super) fn in_state<T: Copy>(base: T, states: &States<T>, context: &Context) -> T {
    let state = context.state;
    let pick = |on: bool, value: Option<T>| value.filter(|_| on);
    pick(state.disabled, states.disabled)
        .or(pick(state.focused, states.focused))
        .or(pick(state.selected, states.selected))
        .unwrap_or(base)
}

pub(super) fn tone_in(tone: Tone, tones: &States<Tone>, context: &Context) -> Tone {
    in_state(tone, tones, context)
}

/// `deviation` on top of `base`: what the deviation sets replaces, the
/// rest of the base stays, as GPUI's hover and active styles refine.
fn merged(base: Style, deviation: Style) -> Style {
    let (base_border, border) = (base.border, deviation.border);
    Style {
        fill: deviation.fill.or(base.fill),
        border: Edges {
            top: border.top.or(base_border.top),
            right: border.right.or(base_border.right),
            bottom: border.bottom.or(base_border.bottom),
            left: border.left.or(base_border.left),
        },
        border_width: deviation.border_width.or(base.border_width),
        radius: deviation.radius.or(base.radius),
    }
}

/// A `div`'s look in the owner's state: the base with the selected, then
/// the focused, then the disabled deviation on top, so disabled wins.
pub(super) fn look_in(look: &Look, state: ActionableState) -> Style {
    [
        (state.selected, look.selected),
        (state.focused, look.focused),
        (state.disabled, look.disabled),
    ]
    .into_iter()
    .filter_map(|(on, deviation)| deviation.filter(|_| on))
    .fold(look.base, merged)
}

/// The style refinement of `deviation` on top of what an element has, for
/// GPUI's hover and active styles.
fn refinement(
    deviation: Style,
    theme: &Theme,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let palette = theme.colors;
    let metrics = theme.metrics;
    move |refinement| {
        let mut target = div();
        *target.style() = refinement;
        let mut target = style::apply_style(target, &deviation, &palette, &metrics);
        target.style().clone()
    }
}

/// A `div`'s look in the context's state, with the hover look keyed to the
/// group of the actionable above. The pressed look needs a stateful
/// element, see [`apply_pressed`].
pub(super) fn apply_look<E: Styled + InteractiveElement>(
    element: E,
    look: &Look,
    context: &Context,
    theme: &Theme,
) -> E {
    let style = look_in(look, context.state);
    let element = style::apply_style(element, &style, &theme.colors, &theme.metrics);
    match (&context.group, look.hover) {
        (Some(group), Some(hover)) => element.group_hover(group.clone(), refinement(hover, theme)),
        _ => element,
    }
}

/// The pressed look of a `div`, keyed to the group of the actionable above.
pub(super) fn apply_pressed(
    element: Stateful<Div>,
    look: &Look,
    context: &Context,
    theme: &Theme,
) -> Stateful<Div> {
    match (&context.group, look.pressed) {
        (Some(group), Some(pressed)) => {
            element.group_active(group.clone(), refinement(pressed, theme))
        }
        _ => element,
    }
}
