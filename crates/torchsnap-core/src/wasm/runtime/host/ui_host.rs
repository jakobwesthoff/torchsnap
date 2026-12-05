// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// ui-host import
//
// `ui-host.notify` queues a message for the calling gadget's open view
// sessions. It is open to every gadget and returns at once.
// =========================================================

use crate::wasm::bindings;

use super::super::GadgetState;

impl bindings::torchsnap::gadget::ui_host::Host for GadgetState {
    fn notify(&mut self, session: Option<u64>, message: String) {
        match &self.notify {
            Some(notify) => notify(session.map(crate::views::SessionId), &message),
            None => {
                let log = self.console.with_op(self.current_op);
                crate::record!(log, Debug, "gadget.ui"; "the gadget has no lane yet, the notify is dropped");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::test_support::{OP, state_with_console};
    use crate::console::{Collector, Level};
    use crate::wasm::bindings::torchsnap::gadget::ui_host::Host;

    #[test]
    fn a_notify_without_a_lane_is_dropped_and_recorded() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);

        state.notify(Some(3), "changed".to_owned());

        let records: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.ui")
            .collect();
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0].level, Level::Debug);
        assert_eq!(
            records[0].message,
            "the gadget has no lane yet, the notify is dropped"
        );
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn a_notify_with_a_lane_reaches_it_with_the_session_and_the_message() {
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        state.notify = Some(Arc::new(move |session, message: &str| {
            sink.lock()
                .expect("never poisoned")
                .push((session, message.to_owned()));
        }));

        state.notify(Some(3), "changed".to_owned());
        state.notify(None, "all".to_owned());

        assert_eq!(
            *seen.lock().expect("never poisoned"),
            [
                (Some(crate::views::SessionId(3)), "changed".to_owned()),
                (None, "all".to_owned()),
            ]
        );
        assert!(
            collector
                .records()
                .iter()
                .all(|record| record.target != "gadget.ui"),
            "a delivered notify is not recorded"
        );
    }
}
