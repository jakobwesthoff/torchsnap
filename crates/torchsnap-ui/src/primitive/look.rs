// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Looks that depend on the state of the nearest actionable: the base look
//! with a deviation per state. Selected, focused and disabled come from
//! the owner through the context; hover and pressed come from GPUI's
//! pointer tracking through the actionable's group.

use gpui::{
    Canvas, Div, InteractiveElement, Stateful, StatefulInteractiveElement, StyleRefinement, Styled,
    div, px,
};
use torchsnap_ui_kit::Edges;
use torchsnap_ui_kit::tokens::{Color, Look, States, Style};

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

/// The colour of a text, time or icon in the context's state.
pub(super) fn color_in(color: Color, colors: &States<Color>, context: &Context) -> Color {
    in_state(color, colors, context)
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
    let theme = *theme;
    move |refinement| {
        let mut target = div();
        *target.style() = refinement;
        let mut target = style::apply_style(target, &deviation, &theme);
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
    let element = style::apply_style(element, &style, theme);
    match (&context.group, look.hover) {
        (Some(group), Some(hover)) => element.group_hover(group.clone(), refinement(hover, theme)),
        _ => element,
    }
}

/// The host's focus ring round a `div` whose look asks for it, while the
/// actionable above is focused and not disabled. The ring follows the
/// `div`'s border and corners in that state. It is a child of the `div`.
pub(super) fn focus_ring(look: &Look, context: &Context, theme: &Theme) -> Option<Canvas<()>> {
    let state = context.state;
    if !(look.focus_ring && state.focused && !state.disabled) {
        return None;
    }
    let style = look_in(look, state);
    let width = px(style.border_width.unwrap_or(style::BORDER_WIDTH));
    let side = |token: Option<Color>| if token.is_some() { width } else { px(0.) };
    let border = gpui::Edges {
        top: side(style.border.top),
        right: side(style.border.right),
        bottom: side(style.border.bottom),
        left: side(style.border.left),
    };
    let radius = match style.radius {
        None => Some(px(0.)),
        Some(radius) => style::corner_radius(radius, theme),
    };
    Some(crate::focus_ring::box_ring(
        border,
        radius,
        theme.colors.focus_ring,
    ))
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
