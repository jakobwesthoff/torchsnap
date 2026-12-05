// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutKeys`: a key combination as key caps side by side.

use crate::flex::h_flex;
use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, px,
};

use super::key_cap::KeyCap;
use crate::a11y::{Accessible, Role};
use crate::keys::spoken_combo;

#[derive(IntoElement)]
pub struct ShortcutKeys {
    caps: Vec<SharedString>,
    /// The id of a row that is one node for assistive technology.
    spoken: Option<ElementId>,
}

impl ShortcutKeys {
    pub const HEIGHT: f32 = KeyCap::HEIGHT;

    /// One cap per entry of `caps`, in the order they are shown. The
    /// caller turns a combination into its caps (modifier glyphs, then
    /// the key), since this crate knows no shortcut syntax.
    pub fn new<T: Into<SharedString>>(caps: impl IntoIterator<Item = T>) -> Self {
        Self {
            caps: caps.into_iter().map(Into::into).collect(),
            spoken: None,
        }
    }

    /// Makes the row one group a reader says as the combination in words
    /// ("Command Shift R"), with the caps inside silent. A row inside a
    /// group that already names the combination stays silent as it is.
    #[must_use]
    pub fn spoken(mut self, id: impl Into<ElementId>) -> Self {
        self.spoken = Some(id.into());
        self
    }

    /// What the row tells assistive technology, if it is a node.
    fn accessible(&self) -> Option<Accessible> {
        self.spoken
            .as_ref()
            .map(|_| Accessible::labelled(Role::Group, spoken_combo(&self.caps, "")))
    }

    #[cfg(test)]
    pub(crate) fn caps(&self) -> &[SharedString] {
        &self.caps
    }
}

impl RenderOnce for ShortcutKeys {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let accessible = self.accessible();
        let row = h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .children(self.caps.into_iter().map(KeyCap::new));
        match (accessible, self.spoken) {
            (Some(accessible), Some(id)) => accessible.apply(row.id(id)).into_any_element(),
            _ => row.into_any_element(),
        }
    }
}

#[cfg(test)]
#[path = "shortcut_keys_tests.rs"]
mod tests;
