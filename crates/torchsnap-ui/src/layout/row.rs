// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Row` layout component: a label with an optional description on
//! the left, a control on the right. A row sits in a `Section`, which
//! frames it with the content inset.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::Handler;
use super::section::Section;
use crate::a11y::{Accessible, Role};
use crate::theme;
use crate::traits::Disableable;

#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    control: Option<AnyElement>,
    on_label_click: Option<Handler>,
    disabled: bool,
}

impl Row {
    /// The height of a row without a description in a section, with the
    /// section's inset. It is the least such a row takes: a taller control
    /// makes the row grow.
    pub const HEIGHT: f32 = 44.0;
    /// The height of a row with a one-line description in a section. It is
    /// the least such a row takes: a description that wraps makes the row
    /// grow.
    pub const HEIGHT_WITH_DESCRIPTION: f32 = 62.0;
    /// The least height of the row itself, which a 24 pt switch fills.
    const CONTENT_HEIGHT: f32 = Self::HEIGHT - 2.0 * Section::INSET_Y;
    /// The least height of the row itself with a one-line description.
    const CONTENT_HEIGHT_WITH_DESCRIPTION: f32 =
        Self::HEIGHT_WITH_DESCRIPTION - 2.0 * Section::INSET_Y;

    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            control: None,
            on_label_click: None,
            disabled: false,
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The control on the right.
    #[must_use]
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Runs when the label or description is clicked. The caller passes
    /// the toggle of its control, so the label acts as the control's
    /// click target.
    #[must_use]
    pub fn on_label_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_label_click = Some(Rc::new(handler));
        self
    }
}

/// The label and description are string children, which GPUI draws as
/// text that assistive technology does not see. The group that holds them
/// carries both as its name.
fn text_accessible(
    label: &SharedString,
    description: Option<&SharedString>,
    disabled: bool,
) -> Accessible {
    match description {
        Some(description) => Accessible::labelled(Role::Group, format!("{label}, {description}")),
        None => Accessible::labelled(Role::Group, label.clone()),
    }
    .disabled(disabled)
}

/// A disabled row ignores clicks on its label.
impl Disableable for Row {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let min_height = if self.description.is_some() {
            Self::CONTENT_HEIGHT_WITH_DESCRIPTION
        } else {
            Self::CONTENT_HEIGHT
        };

        // The label and description form one click target. The control
        // sits beside it, not inside, so a click on the control never
        // reaches the label's handler.
        let text_name = text_accessible(&self.label, self.description.as_ref(), self.disabled);
        let mut text = text_name
            .apply(div().id((self.id.clone(), "label")))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_scale(TextSize::Base, &crate::theme::metrics(cx))
                    .text_color(palette.text)
                    .child(self.label),
            )
            .children(self.description.map(|description| {
                div()
                    .debug_selector(|| "row-description".into())
                    .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
                    .text_color(palette.text_muted)
                    .child(description)
            }));
        if let Some(handler) = self.on_label_click.filter(|_| !self.disabled) {
            text = text
                .cursor_pointer()
                .on_click(move |_: &ClickEvent, window, cx| handler(window, cx));
        }

        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .min_h(px(min_height))
            .child(text)
            .children(self.control.map(|control| div().flex_none().child(control)))
    }
}

#[cfg(test)]
#[path = "row_tests.rs"]
mod tests;
