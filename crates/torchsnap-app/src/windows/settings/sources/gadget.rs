// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetSource`: the source of a gadget's page (architecture section
//! 8.5).
//!
//! Values live under `gadgets.<id>.<key>`. The settings model announces
//! a write to the gadget host, which tells the gadget through the
//! `setting-changed` event of `gadget-events.update`. Stats and actions are asked of the gadget through
//! the gadgets model, by the name of their item.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, SharedString, Subscription, Task, Window};
use serde_json::Value;
use torchsnap_core::gadgets::SettingsActionReply;
use torchsnap_core::settings::page::SettingsPage;
use torchsnap_core::wasm::manifest::GadgetId;

use crate::app_state;
use crate::models::gadgets::GadgetsModel;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::gadgets::{GadgetsPort, PickedFile};
use crate::windows::settings::page_view::{ActionOutcome, PageSource, PageView, StatsTree};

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
        format!("gadgets.{}.{key}", self.id)
    }
}

impl PageSource for GadgetSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings
            .read(cx)
            .get_raw(&self.settings_key(key))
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

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        let answer = self.gadgets.read(cx).settings_action(&self.id, action, cx);
        cx.spawn(async move |_| outcome_of_settings_action(answer.await?))
    }

    fn store_file(
        &self,
        key: &str,
        from: PathBuf,
        cx: &mut App,
    ) -> Task<Result<PickedFile, PortError>> {
        self.gadgets
            .read(cx)
            .store_picked_file(&self.id, key, from, cx)
    }

    fn remove_file(&self, key: &str, cx: &mut App) -> Task<Result<(), PortError>> {
        self.gadgets.read(cx).remove_picked_file(&self.id, key, cx)
    }

    fn views(&self, cx: &App) -> Option<(GadgetId, Arc<dyn GadgetsPort>)> {
        Some((self.id.clone(), Arc::clone(self.gadgets.read(cx).port())))
    }

    fn enabled(&self, cx: &App) -> bool {
        self.gadgets.read(cx).is_enabled(&self.id, cx)
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        // The enabled flag and every value are settings entries.
        cx.observe(&self.settings, move |_, cx| on_change(cx))
    }
}

/// The view of the page `gadget` declares. It is window state under the
/// gadget's id, so it lives while a frame draws it and goes, with its
/// tasks, in the first frame that does not.
pub fn page_view(
    gadget: &GadgetId,
    page: &SettingsPage,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PageView> {
    let models = app_state::models(cx);
    let key = SharedString::from(format!("gadget-page-{gadget}"));
    window.use_keyed_state(key, cx, |window, cx| {
        let source: Rc<dyn PageSource> = Rc::new(GadgetSource::new(
            gadget.clone(),
            models.settings,
            models.gadgets,
        ));
        PageView::new(gadget.to_string(), page.clone(), source, window, cx)
    })
}

// =========================================================
// What a gadget answers
// =========================================================

/// How an action's reply reaches the page. A message of the gadget is a
/// failure: the page shows it in red under the action until the next run.
/// A notice is the plain note under the action that fades after a few
/// seconds. This one function decides between the two.
fn outcome_of_settings_action(reply: SettingsActionReply) -> Result<ActionOutcome, PortError> {
    if let Some(message) = reply.message.filter(|message| !message.is_empty()) {
        return Err(PortError::new(message));
    }
    Ok(ActionOutcome {
        message: reply.notice.filter(|notice| !notice.is_empty()),
    })
}

#[cfg(test)]
#[path = "gadget_tests.rs"]
mod tests;
