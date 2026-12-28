// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ShortcutsPort` over core's `GadgetHost`, which keeps the problems of
//! its latest shortcut registration.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::stream::BoxStream;
use tokio::sync::watch;
use torchsnap_gadget_host::GadgetHost;
use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

use crate::bridge::pump;
use crate::ports::shortcuts::ShortcutsPort;

pub struct CoreShortcuts {
    host: Arc<GadgetHost>,
}

impl CoreShortcuts {
    pub fn new(host: Arc<GadgetHost>) -> Self {
        Self { host }
    }
}

impl ShortcutsPort for CoreShortcuts {
    fn problems(&self) -> BTreeMap<String, ShortcutProblem> {
        self.host.shortcut_problems()
    }

    fn changes(&self) -> BoxStream<'static, ()> {
        problem_changes(self.host.shortcut_problem_changes())
    }

    fn reregister(&self) {
        self.host.notify_shortcut_change();
    }

    /// The gadget runs on core's blocking pool, as for a pressed hotkey.
    fn trigger(&self, gadget: String, shortcut: String) {
        let host = Arc::clone(&self.host);
        torchsnap_base::runtime::spawn_blocking(move || {
            host.trigger_shortcut(&gadget, &shortcut);
        });
    }
}

/// One item for the problems as they are and one for every change of them.
/// The receiver exists before this is called, so no change is lost before
/// the stream is first polled.
fn problem_changes(
    problems: watch::Receiver<BTreeMap<String, ShortcutProblem>>,
) -> BoxStream<'static, ()> {
    pump::watch_stream(problems).map(|_| ()).boxed()
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
