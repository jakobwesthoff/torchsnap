// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ui` actions every window shares and the focus ring.
//!
//! GPUI binds neither Tab nor Shift+Tab, so each window root installs
//! [`focus_bindings`] in its key context and handles [`FocusNext`] and
//! [`FocusPrev`] with [`move_focus`]. A control becomes a tab stop through
//! its focus handle (`cx.focus_handle().tab_stop(true)`). `Confirm` and
//! `Cancel` are bound by the components that take them (a modal, a
//! select).

use gpui::{App, BoxShadow, KeyBinding, StyleRefinement, Window, actions};

use crate::theme;

actions!(
    ui,
    [
        /// Moves focus to the next tab stop.
        FocusNext,
        /// Moves focus to the previous tab stop.
        FocusPrev,
        /// Activates the focused control's primary action.
        Confirm,
        /// Dismisses the focused popover or modal.
        Cancel,
    ]
);

/// Tab and Shift+Tab for a window root whose key context is `context`.
pub fn focus_bindings(context: &str) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("tab", FocusNext, Some(context)),
        KeyBinding::new("shift-tab", FocusPrev, Some(context)),
    ]
}

/// The handler a window root registers for both focus actions.
pub fn move_focus(forward: bool, window: &mut Window, cx: &mut App) {
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
}

/// The style of a control focused from the keyboard, for
/// `focus_visible`: a 2 px ring in the accent colour.
///
/// The ring is an inset box shadow with a spread and no blur. A border of
/// the same width would be part of the box and make a hugging control
/// 4 px wider while it has focus. The shadow is painted below the
/// control's children, so a child that fills the control's edge covers it.
pub fn focus_ring(style: StyleRefinement, cx: &App) -> StyleRefinement {
    let ring = BoxShadow::new(gpui::px(0.), gpui::px(0.), theme::palette(cx).focus_ring)
        .spread_radius(gpui::px(2.))
        .inset();
    let mut style = style;
    style.box_shadow = Some(vec![ring]);
    style
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
        TestAppContext, div,
    };

    use super::*;

    /// A window root with two tab stops and the focus bindings.
    struct TwoFields {
        first: FocusHandle,
        second: FocusHandle,
    }

    impl Render for TwoFields {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .key_context("Probe")
                .on_action(|_: &FocusNext, window, cx| move_focus(true, window, cx))
                .on_action(|_: &FocusPrev, window, cx| move_focus(false, window, cx))
                .child(div().id("first").track_focus(&self.first))
                .child(div().id("second").track_focus(&self.second))
        }
    }

    #[gpui::test]
    fn tab_and_shift_tab_move_between_tab_stops(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(focus_bindings("Probe")));
        let (view, cx) = cx.add_window_view(|_, cx| TwoFields {
            first: cx.focus_handle().tab_stop(true),
            second: cx.focus_handle().tab_stop(true),
        });
        let (first, second) =
            view.read_with(cx, |view, _| (view.first.clone(), view.second.clone()));
        cx.update(|window, cx| window.focus(&first, cx));
        // The tab order is collected while a frame paints.
        cx.run_until_parked();

        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, _| second.is_focused(window)));
        cx.simulate_keystrokes("shift-tab");
        assert!(cx.update(|window, _| first.is_focused(window)));
    }

    #[gpui::test]
    fn the_focus_ring_is_a_2px_inset_spread_shadow_that_leaves_the_border_alone(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            let style = focus_ring(StyleRefinement::default(), cx);
            let ring = theme::palette(cx).focus_ring;
            let shadow = BoxShadow::new(gpui::px(0.), gpui::px(0.), ring)
                .spread_radius(gpui::px(2.))
                .inset();
            assert_eq!(style.box_shadow, Some(vec![shadow]));
            assert_eq!(style.border_widths.top, None);
        });
    }
}
