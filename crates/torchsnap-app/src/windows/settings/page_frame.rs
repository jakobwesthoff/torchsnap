// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame every settings page shares: a title, an optional line of
//! description under it, then the page's content in a column.

use gpui::{
    AnyElement, App, Div, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Stateful, Styled, Window, px,
};
use torchsnap_ui::flex::v_flex;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui::{a11y_text, theme};
use torchsnap_ui_kit::tokens::TextSize;

/// The space between the title block and the content, and between the
/// parts of the content.
const PAGE_GAP: f32 = 16.0;

/// The space between the title and its description.
const TITLE_GAP: f32 = 4.0;

#[derive(IntoElement)]
pub struct SettingsPage {
    id: ElementId,
    title: SharedString,
    description: Option<AnyElement>,
    content: Vec<AnyElement>,
}

impl SettingsPage {
    /// A page titled `title`. `id` names the title's node and is unique per
    /// page, as only one page is shown at a time.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            content: Vec::new(),
        }
    }

    /// The line under the title, drawn by the caller.
    #[must_use]
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }
}

impl ParentElement for SettingsPage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

/// The title line of a page: a level 1 heading that screen readers list
/// and that names the page.
fn heading(id: ElementId, title: SharedString, cx: &App) -> Stateful<Div> {
    a11y_text::heading(id, 1, title)
        .text_scale(TextSize::TwoXl, &theme::metrics(cx))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::palette(cx).text_primary)
}

impl RenderOnce for SettingsPage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = heading(self.id, self.title, cx);
        let head = match self.description {
            Some(description) => v_flex()
                .gap(px(TITLE_GAP))
                .child(title)
                .child(description)
                .into_any_element(),
            None => title.into_any_element(),
        };
        v_flex()
            .gap(px(PAGE_GAP))
            .child(head)
            .children(self.content)
    }
}

#[cfg(test)]
#[path = "page_frame_tests.rs"]
mod tests;
