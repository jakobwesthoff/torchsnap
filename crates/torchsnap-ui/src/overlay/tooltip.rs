// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Tooltip` view: one style for every hint, kept inside the window,
//! and the `TooltipButton` that also shows it on keyboard focus.
//!
//! GPUI places a tooltip at the pointer, moves it to the pointer's other
//! side when it would cross the window's edge and shows it in the
//! window's overlay layer. What it cannot do is shrink a tooltip wider
//! than the window, so the view caps its own width.

use crate::text::label::ScaleStyled;
use gpui::{
    AnyView, App, AppContext, Context, Div, ElementId, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use super::popover::Popover;
use crate::controls::button::Button;
use crate::scroll::child_id;
use crate::theme;

pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    /// The widest a tooltip grows before its text wraps.
    pub const MAX_WIDTH: f32 = 280.0;
    /// The space kept free on each side of the window.
    pub const WINDOW_MARGIN: f32 = 8.0;

    /// The builder `.tooltip(...)` of an element takes.
    pub fn text(
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
    }
}

/// A button whose tooltip also shows while the button has keyboard focus,
/// and which reads the tooltip's text as its description. GPUI shows a
/// tooltip only under the pointer.
#[derive(IntoElement)]
pub struct TooltipButton {
    id: ElementId,
    text: SharedString,
    button: Button,
}

impl TooltipButton {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, button: Button) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            button,
        }
    }
}

/// What a [`TooltipButton`] keeps between frames.
struct HintState {
    handle: FocusHandle,
    /// Escape closed the tooltip, which stays closed until the button
    /// loses focus (a tooltip must be dismissible without moving focus).
    dismissed: bool,
}

impl RenderOnce for TooltipButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let TooltipButton { id, text, button } = self;
        let state = window.use_keyed_state(child_id(&id, "state"), cx, |_, cx| HintState {
            handle: cx.focus_handle(),
            dismissed: false,
        });
        let handle = state.read(cx).handle.clone();

        // Focus from a click or a tap is not a request for the hint: the
        // pointer has its own hover tooltip. Only keyboard focus shows it.
        let focused = handle.is_focused(window) && window.last_input_was_keyboard();
        if !focused && state.read(cx).dismissed {
            state.update(cx, |state, _| state.dismissed = false);
        }
        let open = focused && !state.read(cx).dismissed;

        let dismiss = state.clone();
        let hint = bubble(&text, window, cx);
        let popover = Popover::new(id.clone())
            .open(open)
            .on_dismiss(move |_, cx| {
                dismiss.update(cx, |state, cx| {
                    state.dismissed = true;
                    cx.notify();
                })
            })
            .trigger(button.track_focus(&handle).aria_description(text.clone()))
            .child(hint);
        div()
            .id(child_id(&id, "host"))
            .tooltip(Tooltip::text(text))
            .child(popover)
    }
}

/// The tooltip's look as a plain element, for a hint that is drawn in the
/// window's own tree and not by GPUI's hover tooltip.
fn bubble(text: &SharedString, window: &Window, cx: &App) -> Div {
    let palette = theme::palette(cx);
    let max_width = max_width_for(f32::from(window.viewport_size().width));

    // The tooltip inverts the window: light text on a dark pill in the
    // light appearance and the other way round in the dark one.
    div()
        .debug_selector(|| "tooltip".into())
        .max_w(px(max_width))
        .px(px(8.))
        .py(px(4.))
        .rounded(crate::theme::metrics(cx).radius_md)
        .bg(palette.text)
        .text_color(palette.surface)
        .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
        .child(text.clone())
}

/// The widest a tooltip may be in a window `window_width` points wide.
fn max_width_for(window_width: f32) -> f32 {
    Tooltip::MAX_WIDTH.min((window_width - 2.0 * Tooltip::WINDOW_MARGIN).max(0.0))
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        bubble(&self.text, window, cx)
    }
}

#[cfg(test)]
#[path = "tooltip_tests.rs"]
mod tests;
