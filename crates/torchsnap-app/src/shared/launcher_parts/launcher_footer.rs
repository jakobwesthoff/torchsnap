// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The footer under the result list: the selected entry's key hints, or
//! one error line in their place while an action has failed (ADR 0062).
//! Both forms have the same height. The drawing is the ui crate's
//! `HintBar`; this file maps the launcher's footer state onto it.

use gpui::{App, IntoElement, RenderOnce, SharedString, Window};

use crate::shared::launcher_parts::slots::{FooterState, Hint};
use torchsnap_ui::layout::{HintBar, HintItem};

/// The name of the footer in the window, which its tests find it by.
const ID: &str = "launcher-footer";

#[derive(IntoElement)]
pub struct LauncherFooter {
    content: FooterContent,
}

enum FooterContent {
    Hints(FooterState),
    Error(SharedString),
    Warning(SharedString),
}

impl LauncherFooter {
    /// The footer's height with one line of hints.
    pub const HEIGHT: f32 = HintBar::HEIGHT;

    /// The footer's height with hints on two lines, which is the room a
    /// card reserves for it.
    pub const MAX_HEIGHT: f32 = HintBar::MAX_HEIGHT;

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

    /// One line behind an amber warning icon, cut to the footer's width.
    pub fn warning(message: impl Into<SharedString>) -> Self {
        Self {
            content: FooterContent::Warning(message.into()),
        }
    }
}

fn item(hint: Hint) -> HintItem {
    let item = HintItem::new(hint.combo, hint.label);
    match hint.also {
        Some(also) => item.also(also),
        None => item,
    }
}

impl RenderOnce for LauncherFooter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        match self.content {
            FooterContent::Hints(state) => HintBar::new(
                ID,
                state.primary.map(item),
                state.hints.into_iter().map(item).collect(),
            ),
            FooterContent::Error(message) => HintBar::error(ID, message),
            FooterContent::Warning(message) => HintBar::warning(ID, message),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::ports::launcher::{Action, ActionSlot};
    use torchsnap_ui::test_support::{laid_out_height, probe};

    fn state() -> FooterState {
        FooterState::for_entry(
            &[
                Action::labeled(ActionSlot::Primary, "Open"),
                Action::unlabeled(ActionSlot::Reveal),
            ],
            "Safari",
        )
    }

    #[gpui::test]
    fn the_footer_has_its_fixed_height_in_every_form(cx: &mut TestAppContext) {
        let hints = laid_out_height(cx, || LauncherFooter::hints(state()).into_any_element());
        let error = laid_out_height(cx, || {
            LauncherFooter::error("Safari failed: no such file").into_any_element()
        });
        let warning = laid_out_height(cx, || {
            LauncherFooter::warning("Changed, press again").into_any_element()
        });
        assert_eq!(
            (hints, error, warning),
            (
                LauncherFooter::HEIGHT,
                LauncherFooter::HEIGHT,
                LauncherFooter::HEIGHT
            )
        );
    }

    #[gpui::test]
    fn the_hints_of_an_entry_stand_under_the_footers_name(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || LauncherFooter::hints(state()).into_any_element());
        assert!(cx.debug_bounds("launcher-footer").is_some());
        assert!(cx.debug_bounds("launcher-footer-primary").is_some());
        assert!(cx.debug_bounds("launcher-footer-0").is_some());
        assert!(cx.debug_bounds("launcher-footer-1").is_none());
    }
}
