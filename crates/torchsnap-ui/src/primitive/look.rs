// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Looks that depend on the state of the nearest actionable: the base look
//! with a deviation per state, and the colour of a text, time or icon per
//! state. Selected, focused and disabled come from the owner through the
//! context; hover and pressed come from GPUI's pointer tracking through
//! the actionable's group.

use gpui::{
    AnyElement, Canvas, Div, Element, InteractiveElement, SharedString, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, div, px,
};
use torchsnap_ui_kit::tokens::{Color, Look, States, Style};

use super::{Context, DrawnState, style};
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

/// `element`, a text's or time's box or an icon's glyph, with the hover
/// and the pressed colour of `colors` keyed to the group of the actionable
/// above, as a `div`'s look takes them; GPUI refines them on top of the
/// colour of the owner's state, pressed over hover. A disabled actionable
/// runs nothing, so its leaves keep that colour under the pointer.
///
/// GPUI lays a text out with its colour before the frame knows where the
/// group is, and carries the group's hover and pressed state from frame to
/// frame only for an element with an id, so a leaf with either colour
/// takes the id of its path.
pub(super) fn with_pointer_colours<E>(
    element: E,
    colors: &States<Color>,
    context: &Context,
    theme: &Theme,
) -> AnyElement
where
    E: Element + InteractiveElement + Styled,
{
    let Some(group) =
        pointer_group(context).filter(|_| colors.hover.is_some() || colors.pressed.is_some())
    else {
        return element.into_any();
    };
    let element = with_hover_colour(element, colors, context, theme).id(context.id());
    match colors.pressed {
        // GPUI watches the button only of an element with a hitbox, which
        // a hover colour or a listener gives it.
        Some(pressed) => {
            let pressed = style::colour(pressed, theme);
            element
                .on_mouse_down(gpui::MouseButton::Left, |_, _, _| {})
                .group_active(group, move |style| style.text_color(pressed))
                .into_any()
        }
        None => element.into_any(),
    }
}

/// `element` with the hover colour of `colors` alone, as
/// [`with_pointer_colours`] gives it.
pub(super) fn with_hover_colour<E: InteractiveElement>(
    element: E,
    colors: &States<Color>,
    context: &Context,
    theme: &Theme,
) -> E {
    match (pointer_group(context), colors.hover) {
        (Some(group), Some(hover)) => {
            let hover = style::colour(hover, theme);
            element.group_hover(group, move |style| style.text_color(hover))
        }
        _ => element,
    }
}

/// The group whose pointer states a leaf's colour and a `div`'s look
/// follow: the nearest actionable's, unless it is disabled.
pub(super) fn pointer_group(context: &Context) -> Option<SharedString> {
    context.group.clone().filter(|_| !context.state.disabled)
}

/// `deviation` on top of `base`: what the deviation sets replaces, the
/// rest of the base stays, as GPUI's hover and active styles refine.
fn merged(base: Style, deviation: Style) -> Style {
    Style {
        fill: deviation.fill.or(base.fill),
        border: deviation.border.or(base.border),
        border_sides: deviation.border_sides.or(base.border_sides),
        border_width: deviation.border_width.or(base.border_width),
        radius: deviation.radius.or(base.radius),
    }
}

/// A `div`'s look in the owner's state: the base with the selected, then
/// the focused, then the disabled deviation on top, so disabled wins.
pub(super) fn look_in(look: &Look, state: DrawnState) -> Style {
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
/// GPUI's hover and active styles. A deviation that sets a border colour
/// without sides, or sides without a colour, borders the sides and takes
/// the colour that `current`, the style the element has now, gives it.
pub(super) fn refinement(
    deviation: Style,
    current: Style,
    theme: &Theme,
) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let theme = *theme;
    let deviation = if deviation.border.is_some() || deviation.border_sides.is_some() {
        deviation.with_border_of(current)
    } else {
        deviation
    };
    move |refinement| {
        let mut target = div();
        *target.style() = refinement;
        let mut target = style::apply_style(target, &deviation, &theme);
        target.style().clone()
    }
}

/// A `div`'s look in the context's state, with the hover look keyed to the
/// group of the actionable above. A disabled actionable runs nothing, so
/// the `div` keeps the look of its state under the pointer. The pressed
/// look needs a stateful element, see [`apply_pressed`].
pub(super) fn apply_look<E: Styled + InteractiveElement>(
    element: E,
    look: &Look,
    context: &Context,
    theme: &Theme,
) -> E {
    let style = look_in(look, context.state);
    let element = style::apply_style(element, &style, theme);
    match (pointer_group(context), look.hover) {
        (Some(group), Some(hover)) => element.group_hover(group, refinement(hover, style, theme)),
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
    let drawn = style.drawn_border_sides();
    let side = |drawn| if drawn { width } else { px(0.) };
    let border = gpui::Edges {
        top: side(drawn.top),
        right: side(drawn.right),
        bottom: side(drawn.bottom),
        left: side(drawn.left),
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

/// The pressed look of a `div`, keyed to the group of the actionable above
/// unless it is disabled, as [`apply_look`] keys the hover look.
pub(super) fn apply_pressed(
    element: Stateful<Div>,
    look: &Look,
    context: &Context,
    theme: &Theme,
) -> Stateful<Div> {
    match (pointer_group(context), look.pressed) {
        // GPUI watches the button only of an element with a hitbox, which a
        // `div` without a hover look gets from a listener.
        (Some(group), Some(pressed)) => element
            .on_mouse_down(gpui::MouseButton::Left, |_, _, _| {})
            .group_active(
                group,
                refinement(pressed, look_in(look, context.state), theme),
            ),
        _ => element,
    }
}
