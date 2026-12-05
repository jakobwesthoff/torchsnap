// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a list shows when it has nothing to show: a title, an optional
//! description and icon, centred in the list's place. It is an option of
//! the list, so a reader hears it as the list's one entry and the keys
//! that move through the list can rest on it.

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
                .text_size(px(12.))
                .line_height(px(16.))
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
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .text_center()
                    .child(self.title),
            )
            .children(description)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::a11y::{Accessible, Role};
    use crate::list::ListIcon;
    use crate::test_support::laid_out_height;
    use crate::traits::Selectable;

    #[test]
    fn an_empty_state_is_an_option_named_by_its_title() {
        let empty = EmptyState::new("empty", "No calculations yet");
        assert_eq!(
            empty.accessible(),
            Accessible::labelled(Role::ListBoxOption, "No calculations yet").selected(false)
        );
    }

    #[test]
    fn the_description_is_read_after_the_title() {
        let empty = EmptyState::new("empty", "No calculations yet")
            .description("Copied results show up here");
        assert_eq!(
            empty.accessible(),
            Accessible::labelled(Role::ListBoxOption, "No calculations yet")
                .described("Copied results show up here")
                .selected(false)
        );
    }

    #[test]
    fn a_selected_empty_state_is_reported_selected() {
        let empty = EmptyState::new("empty", "No matches").selected(true);
        assert!(empty.is_selected());
        assert_eq!(empty.accessible().selected, Some(true));
    }

    #[gpui::test]
    fn an_empty_state_grows_with_its_description_and_icon(cx: &mut TestAppContext) {
        let title_only = laid_out_height(cx, || {
            EmptyState::new("empty", "No matches").into_any_element()
        });
        let full = laid_out_height(cx, || {
            EmptyState::new("empty", "No calculations yet")
                .description("Copied results show up here")
                .icon(ListIcon::fallback())
                .into_any_element()
        });
        assert!(title_only > 0.0);
        assert!(full > title_only, "{full} against {title_only}");
    }
}
