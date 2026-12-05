// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Role and label for assistive technology. GPUI reports an element to
//! AccessKit only when it has an id and a role; a control without a visible
//! label also needs an `aria_label` (ADR 0085, best effort).

use gpui::{SharedString, StatefulInteractiveElement};

pub use gpui::Role;

/// What a control tells assistive technology.
#[derive(Debug, Clone, PartialEq)]
pub struct Accessible {
    pub role: Role,
    /// The name read out, for a control that shows no text naming it.
    pub label: Option<SharedString>,
    /// What the control currently holds, for a control whose value is text
    /// that assistive technology cannot read off a child element.
    pub value: Option<SharedString>,
    /// Supporting text read after the name, such as the text of a
    /// tooltip that sighted pointer users get on hover.
    pub description: Option<SharedString>,
    /// The 1-based position of an item in its set and the size of the set,
    /// for a row of a list a reader announces as "3 of 120".
    pub in_set: Option<(usize, usize)>,
}

impl Accessible {
    /// A control whose visible text names it.
    pub fn new(role: Role) -> Self {
        Self {
            role,
            label: None,
            value: None,
            description: None,
            in_set: None,
        }
    }

    /// A control without visible text naming it, such as an icon button.
    pub fn labelled(role: Role, label: impl Into<SharedString>) -> Self {
        Self {
            role,
            label: Some(label.into()),
            value: None,
            description: None,
            in_set: None,
        }
    }

    /// Adds the text the control holds, such as the chosen option of a
    /// select or what a field contains.
    pub fn valued(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Adds supporting text that is read after the name.
    pub fn described(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Places the item at `position` (counted from 1) of `size` items.
    pub fn in_set(mut self, position: usize, size: usize) -> Self {
        self.in_set = Some((position, size));
        self
    }

    /// Sets the role and whichever of label, value and description are
    /// there on `element`.
    pub fn apply<E: StatefulInteractiveElement>(&self, element: E) -> E {
        let element = element.role(self.role);
        let element = match &self.label {
            Some(label) => element.aria_label(label.clone()),
            None => element,
        };
        let element = match &self.value {
            Some(value) => element.aria_value(value.clone()),
            None => element,
        };
        let element = match &self.description {
            Some(description) => element.aria_description(description.clone()),
            None => element,
        };
        match self.in_set {
            Some((position, size)) => element
                .aria_position_in_set(position)
                .aria_size_of_set(size),
            None => element,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, div};

    use super::*;
    use crate::test_support::laid_out_height;

    #[test]
    fn a_labelled_control_carries_its_label() {
        let close = Accessible::labelled(Role::Button, "Close");
        assert_eq!(close.role, Role::Button);
        assert_eq!(
            close.label.as_ref().map(SharedString::as_ref),
            Some("Close")
        );
        assert_eq!(Accessible::new(Role::Switch).label, None);
    }

    #[test]
    fn a_valued_control_carries_its_value_next_to_its_label() {
        let level = Accessible::labelled(Role::ComboBox, "Level").valued("Warnings");
        assert_eq!(level.label.as_deref(), Some("Level"));
        assert_eq!(level.value.as_deref(), Some("Warnings"));
        assert_eq!(Accessible::new(Role::Button).value, None);
    }

    #[test]
    fn a_described_control_carries_its_description() {
        let undo = Accessible::labelled(Role::Button, "Undo").described("Takes the change back");
        assert_eq!(undo.label.as_deref(), Some("Undo"));
        assert_eq!(undo.description.as_deref(), Some("Takes the change back"));
        assert_eq!(Accessible::new(Role::Button).description, None);
    }

    #[test]
    fn an_item_in_a_set_carries_its_position_and_the_size() {
        let row = Accessible::new(Role::ListItem).in_set(3, 120);
        assert_eq!(row.in_set, Some((3, 120)));
        assert_eq!(Accessible::new(Role::ListItem).in_set, None);
    }

    #[gpui::test]
    fn applying_keeps_the_element_as_it_lays_out(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            Accessible::labelled(Role::Button, "Close")
                .apply(div().id("close").h_4().child("x"))
                .into_any_element()
        });
        assert_eq!(height, 16.0);
    }
}
