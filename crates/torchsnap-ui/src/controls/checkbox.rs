// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Checkbox` control: a box with a label that is checked or not.

use std::rc::Rc;

use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Toggled, Window, div, px, svg,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Colors};
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};

/// The Heroicon in the box of a checked checkbox.
const CHECK_ICON_PATH: &str = "heroicons/check.svg";

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: SharedString,
    accessible: Accessible,
    on_change: Option<ChangeHandler>,
}

impl Checkbox {
    /// The row's height, the line height of its label.
    pub const HEIGHT: f32 = 20.0;
    const BOX: f32 = 16.0;

    /// A checkbox whose visible `label` names it. A click on the label
    /// toggles it too.
    pub fn new(id: impl Into<ElementId>, checked: bool, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            checked,
            accessible: Accessible::labelled(Role::CheckBox, label.clone()),
            label,
            on_change: None,
        }
    }

    /// Receives the value the checkbox asks for, the opposite of the one
    /// it shows.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// The box of a checkbox, checked or not, without the label or any
/// interaction. A control that draws its own rows (the multi `Select`)
/// shows it as an indicator.
pub(crate) fn check_box(checked: bool, palette: &Colors) -> Div {
    let check_box = div()
        .debug_selector(|| "checkbox-box".into())
        .size(px(Checkbox::BOX))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1();
    if checked {
        check_box
            .border_color(palette.accent)
            .bg(palette.accent)
            .child(
                svg()
                    .path(CHECK_ICON_PATH)
                    .size(px(12.))
                    .text_color(palette.on_accent),
            )
    } else {
        check_box.border_color(palette.border).bg(palette.surface)
    }
}

/// The corner radius of the focus ring round a checkbox row. The row has
/// no shape of its own.
const ROW_RADIUS: f32 = 6.0;

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let checked = self.checked;
        let handler: Option<Handler> = self.on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!checked, window, cx))
        });

        let check_box = check_box(checked, &palette);

        let row = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(Self::HEIGHT))
            .text_size(px(14.))
            .line_height(px(Self::HEIGHT))
            .text_color(palette.text_primary)
            .child(check_box)
            .child(self.label)
            .aria_toggled(Toggled::from(checked));
        let ring = Ring::kept((self.id, "focus"), ROW_RADIUS, window, cx);
        interactive(row, self.accessible, handler, ring, cx)
    }
}

/// A disabled checkbox takes no focus and reports no change.
impl Disableable for Checkbox {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "checkbox_tests.rs"]
mod tests;
