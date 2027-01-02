// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutsModel`: why global shortcuts do not work, per settings key,
//! over `ShortcutsPort`.
//!
//! One model serves the process, and every shortcut section of every window
//! reads it: [`init`] builds it and [`model`] returns it.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

use crate::bridge::pump;
use crate::ports::shortcuts::ShortcutsPort;

pub struct ShortcutsModel {
    port: Arc<dyn ShortcutsPort>,
    problems: BTreeMap<String, ShortcutProblem>,
    _pump: Task<()>,
}

impl ShortcutsModel {
    pub fn new(port: Arc<dyn ShortcutsPort>, cx: &mut Context<Self>) -> Self {
        // Subscribing first is what keeps a change that lands during the
        // first read: it waits on the stream and the model reads again.
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        Self {
            problems: port.problems(),
            port,
            _pump,
        }
    }

    /// The port the model reads, for code that asks the host to register
    /// the shortcuts again.
    pub fn port(&self) -> Arc<dyn ShortcutsPort> {
        Arc::clone(&self.port)
    }

    /// Why the shortcut stored under `settings_key` is not registered.
    /// `None` while it works.
    pub fn problem(&self, settings_key: &str) -> Option<&ShortcutProblem> {
        self.problems.get(settings_key)
    }

    fn apply(&mut self, (): (), cx: &mut Context<Self>) {
        let fresh = self.port.problems();
        if fresh != self.problems {
            self.problems = fresh;
            cx.notify();
        }
    }
}

// =========================================================
// The process-wide model
// =========================================================

struct Shortcuts(Entity<ShortcutsModel>);

impl Global for Shortcuts {}

/// Builds the model over `port`.
pub fn init(port: Arc<dyn ShortcutsPort>, cx: &mut App) {
    let model = cx.new(|cx| ShortcutsModel::new(port, cx));
    cx.set_global(Shortcuts(model));
}

/// Does what the shortcut `shortcut` of `gadget` does, for a launch with
/// `--trigger`. Does nothing when core did not start, as then no gadget
/// runs.
pub fn trigger(gadget: String, shortcut: String, cx: &mut App) {
    if let Some(shortcuts) = cx.try_global::<Shortcuts>() {
        shortcuts.0.read(cx).port().trigger(gadget, shortcut);
    }
}

/// The shortcuts model. Panics before the `feature_models` step, when no
/// window that shows a shortcut can exist yet.
pub fn model(cx: &App) -> Entity<ShortcutsModel> {
    cx.global::<Shortcuts>().0.clone()
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
