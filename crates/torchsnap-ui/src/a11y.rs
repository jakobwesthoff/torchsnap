// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Role and label for assistive technology. GPUI reports an element to
//! AccessKit only when it has an id and a role; a control without a visible
//! label also needs an `aria_label` (ADR 0085, best effort).

use gpui::{SharedString, StatefulInteractiveElement};

use crate::traits::{Disableable, Selectable};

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
    /// A dialog that blocks the rest of the window while it is open.
    pub modal: bool,
    /// The element and everything in it is left out of the tree that
    /// assistive technology walks.
    pub hidden: bool,
    /// The hint a text input shows while it is empty.
    pub placeholder: Option<SharedString>,
    /// The control takes no input. Set through [`Disableable`].
    pub disabled: bool,
    /// Whether the item is the current choice of its list, `None` for an
    /// item that is not part of a choice. Set through [`Selectable`].
    pub selected: Option<bool>,
    /// Whether a radio button, checkbox or switch is on, `None` for an
    /// element that has no such state.
    pub toggled: Option<bool>,
    /// A polite live region: assistive technology reads its value out
    /// when the node appears or its value changes, without moving focus.
    pub live: bool,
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
            modal: false,
            hidden: false,
            placeholder: None,
            disabled: false,
            selected: None,
            toggled: None,
            live: false,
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
            modal: false,
            hidden: false,
            placeholder: None,
            disabled: false,
            selected: None,
            toggled: None,
            live: false,
        }
    }

    /// A line that assistive technology reads out by itself, such as a
    /// status that changed. macOS announces a live node only when it holds
    /// a value, so the text is the value, and the node stays in the tree
    /// (a hidden node never reaches the reader). A caller that shows the
    /// same text on screen gives the node no size of its own.
    pub fn announcement(text: impl Into<SharedString>) -> Self {
        Self::new(Role::Status).valued(text).live()
    }

    /// Adds the text the control holds, such as the chosen option of a
    /// select or what a field contains.
    #[must_use]
    pub fn valued(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Adds supporting text that is read after the name.
    #[must_use]
    pub fn described(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Places the item at `position` (counted from 1) of `size` items.
    #[must_use]
    pub fn in_set(mut self, position: usize, size: usize) -> Self {
        self.in_set = Some((position, size));
        self
    }

    /// Marks a dialog as modal. GPUI has no `aria_modal`, so the flag goes
    /// onto the AccessKit node itself.
    #[must_use]
    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    /// Leaves the element and its children out of the tree for assistive
    /// technology, as `aria-hidden` does. They stay on screen.
    #[must_use]
    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    /// Makes the node a polite live region. GPUI has no setter for it, so
    /// the setting goes onto the AccessKit node itself.
    #[must_use]
    pub fn live(mut self) -> Self {
        self.live = true;
        self
    }

    /// Whether the element's node needs the flags GPUI has no setter for.
    pub(crate) fn writes_node_flags(&self) -> bool {
        self.modal || self.hidden || self.disabled || self.live
    }

    /// Writes the flags GPUI has no setter for onto the element's node.
    fn write_node(&self, node: &mut gpui::accesskit::Node) {
        if self.modal {
            node.set_modal();
        }
        if self.hidden {
            node.set_hidden();
        }
        if self.disabled {
            node.set_disabled();
        }
        if self.live {
            node.set_live(gpui::accesskit::Live::Polite);
        }
    }

    /// Marks a radio button, checkbox or switch as on or off.
    #[must_use]
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// Adds the hint a text input shows while it is empty.
    #[must_use]
    pub fn placeholdered(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Sets the role and whichever of label, value, description and
    /// placeholder are there on `element`.
    pub fn apply<E: StatefulInteractiveElement>(&self, element: E) -> E {
        let element = self.apply_properties(element);
        if !self.writes_node_flags() {
            return element;
        }
        let flags = self.clone();
        element.a11y_synthetic_children(move |builder| flags.write_node(builder.parent_node()))
    }

    /// Like [`apply`](Self::apply) for an element that also adds synthetic
    /// nodes of its own. An element holds one synthetic-children callback
    /// and a second registration replaces the first, so the flags of this
    /// description and `children` go into a single callback, flags first.
    pub fn apply_with_children<E: StatefulInteractiveElement>(
        &self,
        element: E,
        children: impl FnOnce(&mut gpui::A11ySubtreeBuilder) + 'static,
    ) -> E {
        let flags = self.clone();
        self.apply_properties(element)
            .a11y_synthetic_children(move |builder| {
                flags.write_node(builder.parent_node());
                children(builder);
            })
    }

    fn apply_properties<E: StatefulInteractiveElement>(&self, element: E) -> E {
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
        let element = match self.in_set {
            Some((position, size)) => element
                .aria_position_in_set(position)
                .aria_size_of_set(size),
            None => element,
        };
        let element = match self.selected {
            Some(selected) => element.aria_selected(selected),
            None => element,
        };
        let element = match self.toggled {
            Some(toggled) => element.aria_toggled(gpui::Toggled::from(toggled)),
            None => element,
        };
        match &self.placeholder {
            Some(placeholder) => element.aria_placeholder(placeholder.clone()),
            None => element,
        }
    }
}

impl Disableable for Accessible {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Selectable for Accessible {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.selected == Some(true)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{InteractiveElement, IntoElement, ParentElement, Styled, TestAppContext, div};

    use super::*;
    use crate::test_support::laid_out_height;
    use crate::traits::{Disableable, Selectable};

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

    #[test]
    fn modal_and_hidden_are_written_onto_the_node() {
        use gpui::accesskit::Node;
        let mut node = Node::new(Role::Dialog);
        Accessible::labelled(Role::Dialog, "Install").write_node(&mut node);
        assert!(!node.is_modal() && !node.is_hidden());
        Accessible::labelled(Role::Dialog, "Install")
            .modal()
            .write_node(&mut node);
        assert!(node.is_modal() && !node.is_hidden());
        let mut node = Node::new(Role::Group);
        Accessible::new(Role::Group).hidden().write_node(&mut node);
        assert!(node.is_hidden() && !node.is_modal());
    }

    #[test]
    fn the_disabled_flag_is_written_onto_the_node() {
        use gpui::accesskit::Node;
        let mut node = Node::new(Role::Button);
        Accessible::labelled(Role::Button, "Save").write_node(&mut node);
        assert!(!node.is_disabled());
        Accessible::labelled(Role::Button, "Save")
            .disabled(true)
            .write_node(&mut node);
        assert!(node.is_disabled());
    }

    #[test]
    fn a_flag_that_is_set_and_cleared_writes_nothing() {
        let description = Accessible::new(Role::Button).disabled(true).disabled(false);
        assert!(!description.writes_node_flags());
        assert_eq!(description, Accessible::new(Role::Button));
    }

    #[test]
    fn a_node_is_written_for_modal_hidden_or_disabled_only() {
        assert!(!Accessible::new(Role::Group).writes_node_flags());
        assert!(Accessible::new(Role::Dialog).modal().writes_node_flags());
        assert!(Accessible::new(Role::Group).hidden().writes_node_flags());
        assert!(
            Accessible::new(Role::Button)
                .disabled(true)
                .writes_node_flags()
        );
    }

    #[test]
    fn a_live_region_is_written_onto_the_node_as_polite() {
        use gpui::accesskit::{Live, Node};
        let mut node = Node::new(Role::Status);
        Accessible::new(Role::Status).write_node(&mut node);
        assert_eq!(node.live(), None);
        Accessible::new(Role::Status).live().write_node(&mut node);
        assert_eq!(node.live(), Some(Live::Polite));
        assert!(!node.is_hidden());
    }

    #[test]
    fn a_live_region_needs_the_node_flags() {
        assert!(Accessible::new(Role::Status).live().writes_node_flags());
    }

    /// macOS announces a live node only when it has a value, and a hidden
    /// node never reaches the reader, so an announcement carries its text
    /// as the value and is not hidden.
    #[test]
    fn an_announcement_is_a_visible_polite_status_holding_its_text() {
        let announcement = Accessible::announcement("3 results");
        assert_eq!(announcement.role, Role::Status);
        assert_eq!(announcement.value.as_deref(), Some("3 results"));
        assert!(announcement.live);
        assert!(!announcement.hidden);
        assert_eq!(announcement.label, None);
    }

    #[test]
    fn a_selected_description_keeps_unset_apart_from_not_selected() {
        let unset = Accessible::new(Role::Tab);
        assert_eq!(unset.selected, None);
        assert!(!unset.is_selected());
        let chosen = Accessible::new(Role::Tab).selected(true);
        assert_eq!(chosen.selected, Some(true));
        assert!(chosen.is_selected());
        let other = Accessible::new(Role::Tab).selected(false);
        assert_eq!(other.selected, Some(false));
        assert!(!other.is_selected());
    }

    #[test]
    fn a_toggled_description_keeps_unset_apart_from_off() {
        assert_eq!(Accessible::new(Role::RadioButton).toggled, None);
        let on = Accessible::new(Role::RadioButton).toggled(true);
        let off = Accessible::new(Role::RadioButton).toggled(false);
        assert_eq!((on.toggled, off.toggled), (Some(true), Some(false)));
    }

    #[test]
    fn a_placeholdered_control_carries_its_hint() {
        let search =
            Accessible::labelled(Role::TextInput, "Search").placeholdered("Type to search");
        assert_eq!(search.placeholder.as_deref(), Some("Type to search"));
        assert_eq!(Accessible::new(Role::TextInput).placeholder, None);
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
