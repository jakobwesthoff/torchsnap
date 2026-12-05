// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `DropZone` control: an area that takes files dropped on it from
//! Finder and highlights while files are dragged over it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, ElementId, ExternalPaths, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Colors};
use crate::traits::Disableable;

/// Receives the dropped paths in the order Finder lists them.
type DropHandler = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct DropZone {
    id: ElementId,
    label: SharedString,
    on_drop: Option<DropHandler>,
    disabled: bool,
    content: Vec<AnyElement>,
}

impl DropZone {
    /// The space between the zone's border and its content.
    pub const PADDING: f32 = 16.0;
    /// The dashed border, on each side.
    pub const BORDER: f32 = 1.0;

    /// `label` names the zone for assistive technology, since its content
    /// is free-form.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on_drop: None,
            disabled: false,
            content: Vec::new(),
        }
    }

    #[must_use]
    pub fn on_drop(
        mut self,
        handler: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for DropZone {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(elements);
    }
}

/// The style while files are dragged over the zone.
fn highlighted(mut style: StyleRefinement, palette: &Colors) -> StyleRefinement {
    style.border_color = Some(palette.accent);
    style.background = Some(palette.selection.into());
    style
}

/// The zone is a group named by its label.
fn zone_accessible(label: SharedString, disabled: bool) -> Accessible {
    Accessible::labelled(Role::Group, label).disabled(disabled)
}

impl RenderOnce for DropZone {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let disabled = self.disabled;

        let zone = zone_accessible(self.label, disabled)
            .apply(div().id(self.id))
            .flex()
            .flex_col()
            .flex_none()
            .p(px(Self::PADDING))
            .rounded(crate::theme::metrics(cx).radius_xl)
            .border(px(Self::BORDER))
            .border_dashed()
            .border_color(palette.border)
            .children(self.content);
        if disabled {
            return zone;
        }

        // Dragged files show as `ExternalPaths` while they are over the
        // window, so the same type keys the highlight and the drop.
        let zone = zone
            .drag_over::<ExternalPaths>(move |style, _, _, _| highlighted(style, &palette))
            .can_drop(|dragged, _, _| dragged.is::<ExternalPaths>());
        match self.on_drop {
            Some(handler) => zone.on_drop::<ExternalPaths>(move |dropped, window, cx| {
                handler(dropped.paths(), window, cx)
            }),
            None => zone,
        }
    }
}

/// A disabled zone neither highlights nor takes drops.
impl Disableable for DropZone {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "drop_zone_tests.rs"]
mod tests;
