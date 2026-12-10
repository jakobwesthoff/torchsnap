// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Role and label for assistive technology. GPUI reports an element to
//! AccessKit only when it has an id and a role; a control without a visible
//! label also needs an `aria_label` (ADR 0038, best effort).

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
    /// Whether the control shows what it controls, `None` for a control
    /// that has no such state.
    pub expanded: Option<bool>,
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
            expanded: None,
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
            expanded: None,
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

    /// Marks a control as showing (`true`) or hiding what it controls.
    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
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
        let element = match self.expanded {
            Some(expanded) => element.aria_expanded(expanded),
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
#[path = "a11y_tests.rs"]
mod tests;
