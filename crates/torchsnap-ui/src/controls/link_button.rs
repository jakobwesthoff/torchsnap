// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `LinkButton` control: text that opens an address outside the app,
//! drawn as a link. It carries the accent colour of text, is underlined and
//! ends in the icon of a link that leaves the window.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div,
};

use crate::a11y::{Accessible, Role};
use crate::assets::HeroIconAssets;
use crate::icon::Icon;
use crate::text::label::ScaleStyled;
use crate::theme::{IconStep, Metrics, Theme};
use torchsnap_ui_kit::tokens::{Color, Step, TextSize};

use super::interaction::{Handler, Ring, interactive};

/// The icon that ends a link.
const EXTERNAL_ICON: &str = "arrow-top-right-on-square";

#[derive(IntoElement)]
pub struct LinkButton {
    id: ElementId,
    label: SharedString,
    accessible: Accessible,
    on_click: Option<Handler>,
}

impl LinkButton {
    /// A link whose visible `label` names it for assistive technology.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            accessible: Accessible::labelled(Role::Link, label.clone()),
            label,
            on_click: None,
        }
    }

    /// Runs on a click, and on Enter or Space while focused.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for LinkButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let colors = &theme.colors;
        let corner = theme.metrics.radius_sm;
        let link = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(Metrics::space(1.0))
            .rounded(corner)
            .text_scale(TextSize::Md, &theme.metrics)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(colors.accent_text)
            .child(div().underline().child(self.label))
            .child(
                Icon::hero(&HeroIconAssets::new(), EXTERNAL_ICON)
                    .size(IconStep::Sm)
                    .color(Color::Accent(Step::of(11))),
            );
        let ring = Ring::kept((self.id, "focus"), f32::from(corner), window, cx);
        interactive(link, self.accessible, self.on_click, ring, cx)
    }
}

#[cfg(test)]
#[path = "link_button_tests.rs"]
mod tests;
