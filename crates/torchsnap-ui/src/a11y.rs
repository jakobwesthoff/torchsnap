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
}

impl Accessible {
    /// A control whose visible text names it.
    pub fn new(role: Role) -> Self {
        Self { role, label: None }
    }

    /// A control without visible text naming it, such as an icon button.
    pub fn labelled(role: Role, label: impl Into<SharedString>) -> Self {
        Self {
            role,
            label: Some(label.into()),
        }
    }

    /// Sets the role and, if there is one, the label on `element`.
    pub fn apply<E: StatefulInteractiveElement>(&self, element: E) -> E {
        let element = element.role(self.role);
        match &self.label {
            Some(label) => element.aria_label(label.clone()),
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
