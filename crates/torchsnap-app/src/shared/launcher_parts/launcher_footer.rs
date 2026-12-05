// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The footer under the result list (`LauncherFooter.tsx`): the selected
//! entry's key hints, or one error line in their place while an action
//! has failed (ADR 0062). Both forms have the same height.

use gpui::{App, Div, SharedString, Window, div, prelude::*, px, svg};

use super::KeyBindingPill;
use crate::shared::launcher_parts::slots::{FooterState, Hint};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::overlay::tooltip::Tooltip;
use torchsnap_ui::theme::{self, Palette};

#[derive(IntoElement)]
pub struct LauncherFooter {
    content: FooterContent,
}

enum FooterContent {
    Hints(FooterState),
    Error(SharedString),
}

impl LauncherFooter {
    /// `border-t py-2.5` around a row of key caps.
    pub const HEIGHT: f32 = 1.0 + 10.0 + KeyBindingPill::HEIGHT + 10.0;

    /// The primary hint on the left, the other hints on the right. The
    /// caller leaves out a footer whose state is empty.
    pub fn hints(state: FooterState) -> Self {
        Self {
            content: FooterContent::Hints(state),
        }
    }

    /// One red line, cut to the footer's width.
    pub fn error(message: impl Into<SharedString>) -> Self {
        Self {
            content: FooterContent::Error(message.into()),
        }
    }
}

impl RenderOnce for LauncherFooter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        match self.content {
            FooterContent::Hints(state) => hints_footer(state, &palette),
            FooterContent::Error(message) => error_footer(message, &palette),
        }
    }
}

/// `border-t px-5 py-2.5`: primary hint left, the other hints right.
fn hints_footer(state: FooterState, palette: &Palette) -> Div {
    let has_primary = state.primary.is_some();
    div()
        .flex()
        .items_center()
        .justify_between()
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .children(state.primary.map(|primary| hint(primary, palette)))
        // An empty left item keeps the hints on the right when there is
        // no primary hint.
        .when(!has_primary, |footer| footer.child(div()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .children(state.hints.into_iter().map(|item| hint(item, palette))),
        )
}

/// `inline-flex items-center gap-1.5 text-xs text-text-muted`.
fn hint(hint: Hint, palette: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(palette.text_muted)
        .child(KeyBindingPill::new(&hint.combo))
        .child(SharedString::from(hint.label))
}

/// The line is cut to one row, so the label carries the whole message
/// for assistive technology.
fn error_accessible(message: &SharedString) -> Accessible {
    Accessible::labelled(Role::Alert, message.clone())
}

/// `border-t px-5 py-2.5 text-xs text-red-500`, `leading-5` so the line
/// is as high as the key caps.
fn error_footer(message: SharedString, palette: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .text_size(px(12.))
        .line_height(px(20.))
        .text_color(palette.error)
        .child(
            svg()
                .path("heroicons/exclamation-triangle.svg")
                .size(px(16.))
                .flex_none()
                .text_color(palette.error),
        )
        // The line is cut to one row, so the tooltip carries the whole
        // message.
        .child(
            error_accessible(&message)
                .apply(div().id("footer-error"))
                .flex_1()
                .min_w_0()
                .truncate()
                .tooltip(Tooltip::text(message.clone()))
                .child(message),
        )
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::ports::launcher::{Action, ActionSlot};
    use torchsnap_ui::test_support::laid_out_height;

    #[gpui::test]
    fn the_hints_footer_has_its_fixed_height(cx: &mut TestAppContext) {
        let state = FooterState::for_entry(
            &[
                Action::labeled(ActionSlot::Primary, "Open"),
                Action::unlabeled(ActionSlot::Reveal),
            ],
            "Safari",
        );
        let height = laid_out_height(cx, move || {
            LauncherFooter::hints(state.clone()).into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }

    #[gpui::test]
    fn a_footer_without_primary_hint_has_the_same_height(cx: &mut TestAppContext) {
        let state = FooterState::for_entry(&[Action::unlabeled(ActionSlot::Copy)], "Safari");
        let height = laid_out_height(cx, move || {
            LauncherFooter::hints(state.clone()).into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }

    #[gpui::test]
    fn the_error_line_shows_its_full_text_as_a_tooltip_on_hover(cx: &mut TestAppContext) {
        let (bounds, cx) = torchsnap_ui::test_support::probe(cx, || {
            LauncherFooter::error("Safari failed: no such file or directory").into_any_element()
        });
        assert!(cx.debug_bounds("tooltip").is_none());

        cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some(), "no tooltip on hover");
    }

    #[test]
    fn the_error_line_is_an_alert_that_carries_the_whole_message() {
        let message: SharedString = "Safari failed: no such file or directory".into();
        assert_eq!(
            error_accessible(&message),
            Accessible::labelled(Role::Alert, message)
        );
    }

    #[gpui::test]
    fn the_error_footer_has_the_same_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            LauncherFooter::error("Safari failed: no such file").into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }
}
