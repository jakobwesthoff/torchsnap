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

use gpui::{
    AnyView, App, AppContext, Context, Div, ElementId, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px,
};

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
        .rounded(px(6.))
        .bg(palette.text_primary)
        .text_color(palette.surface)
        .text_size(px(12.))
        .line_height(px(16.))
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
mod tests {
    use gpui::{
        InteractiveElement, IntoElement, Modifiers, ParentElement, StatefulInteractiveElement,
        Styled, TestAppContext, div, px,
    };

    use super::*;
    use crate::controls::testing::{click, focus_first_tab_stop, press, target};
    use crate::test_support::probe;

    fn undo() -> TooltipButton {
        TooltipButton::new(
            "undo-tip",
            "Undo this change before it takes effect",
            Button::new("undo", "Undo"),
        )
    }

    /// Draws a frame without any input, as a re-render by the owner does.
    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn keyboard_focus_shows_the_tooltip(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(undo()));
        assert!(cx.debug_bounds("tooltip").is_none());
        focus_first_tab_stop(cx);
        redraw(cx);
        redraw(cx);
        assert!(
            cx.debug_bounds("tooltip").is_some(),
            "no tooltip for the focused button"
        );
    }

    #[gpui::test]
    fn the_tooltip_sits_below_the_button(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(undo()));
        focus_first_tab_stop(cx);
        redraw(cx);
        redraw(cx);
        let button = cx.debug_bounds("target").expect("the button");
        let tooltip = cx.debug_bounds("tooltip").expect("the tooltip");
        assert!(tooltip.top() >= button.bottom());
        assert_eq!(tooltip.left(), button.left());
    }

    #[gpui::test]
    fn a_click_focuses_the_button_without_a_tooltip(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(undo()));
        click(cx);
        redraw(cx);
        redraw(cx);
        assert!(cx.debug_bounds("tooltip").is_none());
    }

    #[gpui::test]
    fn escape_hides_the_tooltip_until_focus_comes_back(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(undo()));
        focus_first_tab_stop(cx);
        redraw(cx);
        redraw(cx);
        assert!(cx.debug_bounds("tooltip").is_some());
        press(cx, "escape");
        redraw(cx);
        assert!(cx.debug_bounds("tooltip").is_none());
    }

    #[gpui::test]
    fn the_pointer_still_shows_the_tooltip(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(undo()));
        let button = cx.debug_bounds("target").expect("the button");
        cx.simulate_mouse_move(button.center(), None, Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some());
    }

    #[test]
    fn a_wide_window_leaves_the_cap_alone() {
        assert_eq!(max_width_for(1024.0), Tooltip::MAX_WIDTH);
    }

    #[test]
    fn a_narrow_window_keeps_its_margins_free() {
        assert_eq!(max_width_for(200.0), 200.0 - 2.0 * Tooltip::WINDOW_MARGIN);
    }

    #[test]
    fn a_window_smaller_than_the_margins_gives_zero() {
        assert_eq!(max_width_for(10.0), 0.0);
    }

    #[gpui::test]
    fn a_tooltip_near_the_right_edge_stays_inside_the_window(cx: &mut TestAppContext) {
        const LONG: &str = "Starts Torchsnap when you log in, so the launcher is ready the first time you press the hotkey";
        let (_, cx) = probe(cx, || {
            div()
                .child(
                    div()
                        .id("target")
                        .debug_selector(|| "target".into())
                        .ml(px(990.))
                        .size(px(30.))
                        .tooltip(Tooltip::text(LONG)),
                )
                .into_any_element()
        });
        let window_width = cx.update(|window, _| f32::from(window.viewport_size().width));
        let target = cx.debug_bounds("target").expect("the target");
        cx.simulate_mouse_move(target.center(), None, Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        let tooltip = cx
            .debug_bounds("tooltip")
            .expect("the tooltip shows on hover");
        assert!(f32::from(tooltip.left()) >= 0.0, "{tooltip:?}");
        assert!(f32::from(tooltip.right()) <= window_width, "{tooltip:?}");
        assert!(f32::from(tooltip.size.width) <= Tooltip::MAX_WIDTH);
    }
}
