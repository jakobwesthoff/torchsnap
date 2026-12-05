// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notice under the search row that names gadgets which failed to
//! start, with a button to the Gadgets settings page and one to dismiss
//! the notice.

use std::rc::Rc;

use gpui::{App, SharedString, Window, div, prelude::*, px, svg};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::{Button, ButtonSize};
use torchsnap_ui::theme;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherNotice {
    message: SharedString,
    on_open: Option<Handler>,
    on_dismiss: Option<Handler>,
}

impl LauncherNotice {
    /// Padding, the small buttons and the divider below.
    pub const HEIGHT: f32 = 8.0 + Button::SMALL_HEIGHT + 8.0 + 1.0;

    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            on_open: None,
            on_dismiss: None,
        }
    }

    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for LauncherNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let mut open = Button::new("gadget-notice-open", "Gadget settings").size(ButtonSize::Small);
        if let Some(handler) = self.on_open {
            open = open.on_click(move |window, cx| handler(window, cx));
        }
        let mut dismiss = Button::new("gadget-notice-dismiss", "Dismiss").size(ButtonSize::Small);
        if let Some(handler) = self.on_dismiss {
            dismiss = dismiss.on_click(move |window, cx| handler(window, cx));
        }

        div()
            .debug_selector(|| "gadget-notice".into())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(Self::HEIGHT))
            .flex_none()
            .px(px(20.))
            .border_b(px(1.))
            .border_color(palette.border)
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.error)
            .child(
                svg()
                    .path("heroicons/exclamation-triangle.svg")
                    .size(px(16.))
                    .flex_none()
                    .text_color(palette.error),
            )
            // The line is cut to one row, so the label carries the whole
            // message for assistive technology.
            .child(
                Accessible::labelled(Role::Alert, self.message.clone())
                    .apply(div().id("gadget-notice-text"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.message),
            )
            .child(
                div()
                    .debug_selector(|| "gadget-notice-open".into())
                    .child(open),
            )
            .child(
                div()
                    .debug_selector(|| "gadget-notice-dismiss".into())
                    .child(dismiss),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use torchsnap_ui::test_support::laid_out_height;

    use super::*;

    #[gpui::test]
    fn the_notice_has_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            LauncherNotice::new("Clipboard failed to start").into_any_element()
        });
        assert_eq!(height, LauncherNotice::HEIGHT);
    }
}
