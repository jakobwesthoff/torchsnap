// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `SwitchRow`: a `Row` whose control is a `Switch`, with the label
//! as a second click target for it.

use std::rc::Rc;

use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

use super::row::Row;
use super::selectable;
use crate::controls::Switch;
use crate::traits::Disableable;

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SwitchRow {
    row_id: ElementId,
    switch_id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    checked: bool,
    disabled: bool,
    selector: Option<String>,
    on_change: Option<ChangeHandler>,
}

impl SwitchRow {
    /// A row that shows `label` with a switch that is `checked` or not.
    /// The ids must differ from every other id in the window.
    pub fn new(
        row_id: impl Into<ElementId>,
        switch_id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        checked: bool,
    ) -> Self {
        Self {
            row_id: row_id.into(),
            switch_id: switch_id.into(),
            label: label.into(),
            description: None,
            checked,
            disabled: false,
            selector: None,
            on_change: None,
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Wraps the switch in a [`selectable()`] so a test finds it by
    /// `selector`.
    #[must_use]
    pub fn selector(mut self, selector: impl Into<String>) -> Self {
        self.selector = Some(selector.into());
        self
    }

    /// Receives the value the row asks for, the opposite of the one it
    /// shows, when the switch or the label is clicked. The caller decides
    /// whether to show it.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// A disabled row disables its switch and ignores clicks on its label.
impl Disableable for SwitchRow {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for SwitchRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let wanted = !self.checked;
        let mut switch =
            Switch::new(self.switch_id, self.checked, self.label.clone()).disabled(self.disabled);
        if let Some(on_change) = self.on_change.clone() {
            switch = switch.on_change(move |wanted, window, cx| on_change(*wanted, window, cx));
        }
        let control = match self.selector {
            Some(selector) => selectable(selector, switch).into_any_element(),
            None => switch.into_any_element(),
        };
        let mut row = Row::new(self.row_id, self.label)
            .control(control)
            .disabled(self.disabled);
        if let Some(description) = self.description {
            row = row.description(description);
        }
        if let Some(on_change) = self.on_change {
            row = row.on_label_click(move |window, cx| on_change(wanted, window, cx));
        }
        row
    }
}

#[cfg(test)]
#[path = "switch_row_tests.rs"]
mod tests;
