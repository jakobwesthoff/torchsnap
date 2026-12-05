// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notice under the search row: one line, a button that acts on what
//! it says (by default a link to the Gadgets settings page, for gadgets
//! that failed to start) and one to dismiss it.

use std::rc::Rc;

use gpui::{App, SharedString, Window, div, prelude::*, px, svg};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::Button;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherNotice {
    message: SharedString,
    /// What assistive technology reads instead of the cut-off line.
    description: Option<SharedString>,
    /// Prefix of the element ids and debug selectors.
    ids: &'static str,
    open_label: SharedString,
    on_open: Option<Handler>,
    on_dismiss: Option<Handler>,
}

impl LauncherNotice {
    /// Padding, the small buttons and the divider below.
    pub const HEIGHT: f32 = 8.0 + Button::SMALL_HEIGHT + 8.0 + 1.0;

    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            description: None,
            ids: "gadget-notice",
            open_label: "Gadget settings".into(),
            on_open: None,
            on_dismiss: None,
        }
    }

    /// Names the notice's elements `<ids>`, `<ids>-text`, `<ids>-open` and
    /// `<ids>-dismiss`, for a second kind of notice.
    #[must_use]
    pub fn ids(mut self, ids: &'static str) -> Self {
        self.ids = ids;
        self
    }

    #[must_use]
    pub fn open_label(mut self, label: impl Into<SharedString>) -> Self {
        self.open_label = label.into();
        self
    }

    /// The full text for assistive technology, when the visible line is
    /// shorter than what the notice has to say.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    #[must_use]
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    #[must_use]
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for LauncherNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let ids = self.ids;
        let mut open = Button::new(format!("{ids}-open"), self.open_label.clone()).small();
        if let Some(handler) = self.on_open {
            open = open.on_click(move |window, cx| handler(window, cx));
        }
        let mut dismiss = Button::new(format!("{ids}-dismiss"), "Dismiss").small();
        if let Some(handler) = self.on_dismiss {
            dismiss = dismiss.on_click(move |window, cx| handler(window, cx));
        }

        div()
            .debug_selector(move || ids.into())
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
                Accessible::labelled(
                    Role::Alert,
                    self.description
                        .clone()
                        .unwrap_or_else(|| self.message.clone()),
                )
                .apply(div().id(SharedString::from(format!("{ids}-text"))))
                .flex_1()
                .min_w_0()
                .truncate()
                .child(self.message),
            )
            .child(
                div()
                    .debug_selector(move || format!("{ids}-open"))
                    .child(open),
            )
            .child(
                div()
                    .debug_selector(move || format!("{ids}-dismiss"))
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
