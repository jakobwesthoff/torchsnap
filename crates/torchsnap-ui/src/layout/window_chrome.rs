// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `WindowChrome` layout component: the frame around the content of
//! an auxiliary window whose title bar is transparent. The native traffic
//! lights stay where the platform puts them; the chrome draws the title
//! strip and the area the window is dragged by.

use crate::flex::v_flex;
use crate::text::label::ScaleStyled;
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, WindowControlArea, div, px,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::theme;

#[derive(IntoElement)]
pub struct WindowChrome {
    title: Option<SharedString>,
    content: Vec<AnyElement>,
}

impl WindowChrome {
    /// The height of the title strip, which is also where the traffic
    /// lights sit.
    pub const TITLE_HEIGHT: f32 = 38.0;

    pub fn new() -> Self {
        Self {
            title: None,
            content: Vec::new(),
        }
    }

    /// A centred title in the strip. Without one the window has no strip,
    /// as in the settings window where the traffic lights sit in the
    /// sidebar.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
}

impl Default for WindowChrome {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for WindowChrome {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

impl RenderOnce for WindowChrome {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);

        let strip = self.title.map(|title| {
            div()
                .debug_selector(|| "window-chrome-title-strip".into())
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(Self::TITLE_HEIGHT))
                .border_b_1()
                .border_color(palette.border)
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .debug_selector(|| "window-chrome-title".into())
                        .text_scale(TextSize::Md, &crate::theme::metrics(cx))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child(title),
                )
        });

        v_flex()
            .size_full()
            .bg(palette.surface)
            .children(strip)
            .child(div().flex_1().min_h_0().children(self.content))
    }
}

#[cfg(test)]
#[path = "window_chrome_tests.rs"]
mod tests;
