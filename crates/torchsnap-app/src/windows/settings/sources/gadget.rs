// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetSource`: the source of a gadget's page (ADR 28).
//!
//! Values live under `gadgets.<id>.<key>`. The settings model announces
//! a write to the gadget host, which tells the gadget through the
//! `setting-changed` event of `gadget-events.update`. Stats and actions are asked of the gadget through
//! the gadgets model, by the name of their item.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, Subscription, Task};
use serde_json::Value;
use torchsnap_base::settings::gadget_setting_key;
use torchsnap_gadget_manifest::GadgetId;

use crate::models::gadgets::GadgetsModel;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::activation::UserActivation;
use crate::ports::gadgets::GadgetsPort;
use crate::services::interaction::InteractionCounter;
use crate::windows::settings::page_view::{PageSource, StatsTree};

pub struct GadgetSource {
    id: GadgetId,
    settings: Entity<SettingsModel>,
    gadgets: Entity<GadgetsModel>,
}

impl GadgetSource {
    pub fn new(
        id: GadgetId,
        settings: Entity<SettingsModel>,
        gadgets: Entity<GadgetsModel>,
    ) -> Self {
        Self {
            id,
            settings,
            gadgets,
        }
    }

    fn settings_key(&self, key: &str) -> String {
        gadget_setting_key(&self.id, key)
    }
}

impl PageSource for GadgetSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings
            .read(cx)
            .get_raw(&self.settings_key(key))
            .cloned()
    }

    fn default_value(&self, key: &str, cx: &App) -> Option<Value> {
        self.gadgets
            .read(cx)
            .gadgets()
            .iter()
            .find(|gadget| gadget.id == self.id)?
            .setting_defaults
            .get(key)
            .cloned()
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App) {
        let key = self.settings_key(key);
        self.settings
            .update(cx, |settings, cx| settings.set_raw(&key, value, cx));
    }

    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<StatsTree, PortError>> {
        self.gadgets.read(cx).stats(&self.id, source, cx)
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<(), PortError>> {
        #[expect(
            clippy::disallowed_methods,
            reason = "the click on the button is the user's input that runs the action"
        )]
        let activation =
            UserActivation::from_user_input(cx.default_global::<InteractionCounter>().bump());
        self.gadgets
            .read(cx)
            .settings_action(&self.id, action, activation, cx)
    }

    fn views(&self, cx: &App) -> Option<(GadgetId, Arc<dyn GadgetsPort>)> {
        let gadgets = self.gadgets.read(cx);
        // A gadget its crashes turned off has no run a view could belong to.
        gadgets
            .crash(&self.id)
            .is_none()
            .then(|| (self.id.clone(), Arc::clone(gadgets.port())))
    }

    fn enabled(&self, cx: &App) -> bool {
        self.gadgets.read(cx).is_enabled(&self.id, cx)
    }

    fn observe(&self, cx: &mut App, on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        // The enabled flag and every value are settings entries. The gadgets
        // model changes when the gadget starts, stops or fails to start.
        let on_change = Rc::new(RefCell::new(on_change));
        let on_gadgets_change = Rc::clone(&on_change);
        Subscription::join(
            cx.observe(&self.settings, move |_, cx| (on_change.borrow_mut())(cx)),
            cx.observe(&self.gadgets, move |_, cx| {
                (on_gadgets_change.borrow_mut())(cx)
            }),
        )
    }
}

#[cfg(test)]
#[path = "gadget_tests.rs"]
mod tests;
