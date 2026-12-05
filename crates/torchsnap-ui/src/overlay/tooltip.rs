// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Tooltip` view: one style for every hint, kept inside the window.
//!
//! GPUI places a tooltip at the pointer, moves it to the pointer's other
//! side when it would cross the window's edge and shows it in the
//! window's overlay layer. What it cannot do is shrink a tooltip wider
//! than the window, so the view caps its own width.

use gpui::{
    AnyView, App, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, px,
};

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

/// The widest a tooltip may be in a window `window_width` points wide.
fn max_width_for(window_width: f32) -> f32 {
    Tooltip::MAX_WIDTH.min((window_width - 2.0 * Tooltip::WINDOW_MARGIN).max(0.0))
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        InteractiveElement, IntoElement, Modifiers, ParentElement, StatefulInteractiveElement,
        Styled, TestAppContext, div, px,
    };

    use super::*;
    use crate::test_support::probe;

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
