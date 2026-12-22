// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutsPort` over core's `GadgetHost`, which keeps the problems of
//! its latest shortcut registration.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::stream::BoxStream;
use tokio::sync::broadcast;
use torchsnap_gadget_host::GadgetHost;
use torchsnap_gadget_services::host_api::host::{HostEvent, HostServices};
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

use crate::bridge::pump::{self, Broadcast};
use crate::ports::shortcuts::ShortcutsPort;

pub struct CoreShortcuts {
    host: Arc<GadgetHost>,
    services: Arc<dyn HostServices>,
    /// The host's events, as `HostServices::emit` sends them.
    events: broadcast::Sender<HostEvent>,
}

impl CoreShortcuts {
    pub fn new(
        host: Arc<GadgetHost>,
        services: Arc<dyn HostServices>,
        events: broadcast::Sender<HostEvent>,
    ) -> Self {
        Self {
            host,
            services,
            events,
        }
    }
}

/// Whether a host event means the problems may differ now. A lag may have
/// swallowed such an event.
fn affects_problems(item: &Broadcast<HostEvent>) -> bool {
    matches!(
        item,
        Broadcast::Item(HostEvent::ShortcutProblemsChanged) | Broadcast::Lagged(_)
    )
}

impl ShortcutsPort for CoreShortcuts {
    fn problems(&self) -> BTreeMap<String, ShortcutProblem> {
        self.host.shortcut_problems()
    }

    fn changes(&self) -> BoxStream<'static, ()> {
        problem_changes(&self.events)
    }

    fn reregister(&self) {
        self.host.notify_shortcut_change();
    }

    /// The gadget runs on core's blocking pool, as for a pressed hotkey.
    fn trigger(&self, gadget: String, shortcut: String) {
        let host = Arc::clone(&self.host);
        let services = Arc::clone(&self.services);
        torchsnap_base::runtime::spawn_blocking(move || {
            host.trigger_shortcut(&*services, &gadget, &shortcut);
        });
    }
}

/// The events that affect the problems, as one item each. `subscribe`
/// runs when this is called, not when the stream is first polled.
fn problem_changes(events: &broadcast::Sender<HostEvent>) -> BoxStream<'static, ()> {
    pump::broadcast_stream(events.subscribe())
        .filter(|item| std::future::ready(affects_problems(item)))
        .map(|_| ())
        .boxed()
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
