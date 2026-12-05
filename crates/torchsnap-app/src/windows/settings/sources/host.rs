// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `HostSource`: the source of the host's own pages. Keys are settings
//! keys as stored; stats and actions go to whatever answers
//! [`HostCalls`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{App, Entity, Subscription, Task};
use serde_json::Value;

use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::windows::settings::page_view::{ActionOutcome, PageSource, StatLine};

/// What a host page's `stats` and `action` items name: core calls such
/// as clearing the frecency history. The maintenance model answers them.
pub trait HostCalls {
    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>>;
    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>>;
}

pub struct HostSource {
    settings: Entity<SettingsModel>,
    calls: Rc<dyn HostCalls>,
    defaults: HashMap<String, Value>,
}

impl HostSource {
    pub fn new(settings: Entity<SettingsModel>, calls: Rc<dyn HostCalls>) -> Self {
        Self {
            settings,
            calls,
            defaults: HashMap::new(),
        }
    }

    /// Answers a key that is missing or holds the wrong type with
    /// `defaults`, which is what the host does for its own keys.
    #[must_use]
    pub fn with_defaults(mut self, defaults: HashMap<String, Value>) -> Self {
        self.defaults = defaults;
        self
    }
}

impl PageSource for HostSource {
    fn value(&self, key: &str, cx: &App) -> Option<Value> {
        self.settings.read(cx).get_raw(key).cloned()
    }

    fn default_value(&self, key: &str, _cx: &App) -> Option<Value> {
        self.defaults.get(key).cloned()
    }

    fn set_value(&self, key: &str, value: Value, cx: &mut App) {
        self.settings
            .update(cx, |settings, cx| settings.set_raw(key, value, cx));
    }

    fn stats(&self, source: &str, cx: &mut App) -> Task<Result<Vec<StatLine>, PortError>> {
        self.calls.stats(source, cx)
    }

    fn run(&self, action: &str, cx: &mut App) -> Task<Result<ActionOutcome, PortError>> {
        self.calls.run(action, cx)
    }

    fn enabled(&self, _cx: &App) -> bool {
        true
    }

    fn observe(&self, cx: &mut App, mut on_change: Box<dyn FnMut(&mut App)>) -> Subscription {
        cx.observe(&self.settings, move |_, cx| on_change(cx))
    }
}

/// A scripted `HostCalls` for the tests of views over a `HostSource`.
#[cfg(test)]
#[path = "host_fake_tests.rs"]
pub(crate) mod fake;
