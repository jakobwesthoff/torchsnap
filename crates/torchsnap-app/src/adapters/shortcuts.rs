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
use torchsnap_core::gadget_host::GadgetHost;
use torchsnap_core::host::HostEvent;
use torchsnap_core::shortcuts::ShortcutProblem;

use crate::bridge::pump::{self, Broadcast};
use crate::ports::shortcuts::ShortcutsPort;

pub struct CoreShortcuts {
    host: Arc<GadgetHost>,
    /// The host's events, as `HostServices::emit` sends them.
    events: broadcast::Sender<HostEvent>,
}

impl CoreShortcuts {
    pub fn new(host: Arc<GadgetHost>, events: broadcast::Sender<HostEvent>) -> Self {
        Self { host, events }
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
mod tests {
    use super::*;

    #[test]
    fn only_shortcut_events_and_lags_mean_the_problems_may_differ() {
        assert!(affects_problems(&Broadcast::Item(
            HostEvent::ShortcutProblemsChanged
        )));
        assert!(affects_problems(&Broadcast::Lagged(3)));
        assert!(!affects_problems(&Broadcast::Item(
            HostEvent::GadgetEnableFailuresChanged
        )));
    }

    #[test]
    fn a_subscription_sees_an_event_sent_before_its_first_poll() {
        let (events, _keep) = broadcast::channel(8);
        let mut changes = problem_changes(&events);
        events
            .send(HostEvent::GadgetEnableFailuresChanged)
            .expect("the stream subscribed");
        events
            .send(HostEvent::ShortcutProblemsChanged)
            .expect("the stream subscribed");
        assert_eq!(futures::executor::block_on(changes.next()), Some(()));
    }
}
