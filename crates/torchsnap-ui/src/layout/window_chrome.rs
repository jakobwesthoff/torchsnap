// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `WindowChrome` layout component: the frame around the content of
//! an auxiliary window whose title bar is transparent. The native traffic
//! lights stay where the platform puts them; the chrome draws the title
//! strip and the area the window is dragged by.

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, WindowControlArea, div, px,
};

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
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_secondary)
                        .child(title),
                )
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette.surface)
            .children(strip)
            .child(div().flex_1().min_h_0().children(self.content))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, div, px};

    use super::*;
    use crate::test_support::probe;

    #[gpui::test]
    fn the_title_strip_takes_its_height_and_the_content_the_rest(cx: &mut TestAppContext) {
        let (frame, cx) = probe(cx, || {
            div()
                .h(px(300.))
                .child(
                    WindowChrome::new()
                        .title("Console")
                        .child(div().size_full().debug_selector(|| "chrome-content".into())),
                )
                .into_any_element()
        });
        let strip = cx
            .debug_bounds("window-chrome-title-strip")
            .expect("the strip");
        let body = cx.debug_bounds("chrome-content").expect("the content");
        assert_eq!(f32::from(strip.size.height), WindowChrome::TITLE_HEIGHT);
        assert_eq!(strip.top(), frame.top());
        assert_eq!(
            f32::from(body.size.height),
            300.0 - WindowChrome::TITLE_HEIGHT
        );
    }

    #[gpui::test]
    fn the_title_is_centred(cx: &mut TestAppContext) {
        let (frame, cx) = probe(cx, || {
            div()
                .h(px(300.))
                .child(WindowChrome::new().title("Console"))
                .into_any_element()
        });
        let title = cx.debug_bounds("window-chrome-title").expect("the title");
        let offset = f32::from(title.center().x - frame.center().x);
        assert!(offset.abs() <= 0.5, "off centre by {offset}");
    }

    #[gpui::test]
    fn without_a_title_the_content_fills_the_window(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            div()
                .h(px(300.))
                .child(
                    WindowChrome::new()
                        .child(div().size_full().debug_selector(|| "chrome-content".into())),
                )
                .into_any_element()
        });
        assert!(cx.debug_bounds("window-chrome-title-strip").is_none());
        let body = cx.debug_bounds("chrome-content").expect("the content");
        assert_eq!(f32::from(body.size.height), 300.0);
    }
}
