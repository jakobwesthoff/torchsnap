// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a list shows when it has nothing to show: a title, an optional
//! description and icon, centred in the list's place. It is an option of
//! the list, so a reader hears it as the list's one entry and the keys
//! that move through the list can rest on it.

use crate::text::label::{StepStyled, TextStep};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::*, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme;
use crate::traits::Selectable;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct EmptyState {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    icon: Option<AnyElement>,
    selected: bool,
    on_click: Option<ClickHandler>,
}

impl EmptyState {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            icon: None,
            selected: false,
            on_click: None,
        }
    }

    /// A sentence under the title, such as what fills the list later. It
    /// wraps, so the state grows with it.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// The text children are not read out, so the title names the option
    /// and the description follows it.
    fn accessible(&self) -> Accessible {
        let accessible = Accessible::labelled(Role::ListBoxOption, self.title.clone());
        match &self.description {
            Some(description) => accessible.described(description.clone()),
            None => accessible,
        }
        .selected(self.selected)
    }
}

impl Selectable for EmptyState {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let accessible = self.accessible();
        let description = self.description.map(|description| {
            div()
                .text_step(TextStep::Sm, &crate::theme::metrics(cx))
                .text_color(palette.text_secondary)
                .text_center()
                .child(description)
        });

        // The left border and the selection colour are a list row's, so
        // the state reads as the list's selected entry when it is one.
        accessible
            .apply(div().id(self.id))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .px(px(20.))
            .py(px(24.))
            .border_l(px(2.))
            .border_color(if self.selected {
                palette.accent
            } else {
                gpui::transparent_black()
            })
            .when(self.selected, |state| state.bg(palette.selection))
            .when_some(self.on_click, |state, handler| state.on_click(handler))
            .children(self.icon)
            .child(
                div()
                    .text_step(TextStep::Base, &crate::theme::metrics(cx))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .text_center()
                    .child(self.title),
            )
            .children(description)
    }
}

#[cfg(test)]
#[path = "empty_state_tests.rs"]
mod tests;
