// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::{Arc, Mutex};

use super::super::test_support::{OP, state_with_console};
use crate::bindings::torchsnap::gadget::ui_host::Host;
use torchsnap_base::console::{Collector, Level};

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
        "Dropped a notify(): the gadget takes no events yet"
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
    state.notify = Arc::new(move |session, message: &str| {
        sink.lock()
            .expect("never poisoned")
            .push((session, message.to_owned()));
        true
    });

    state.notify(Some(3), "changed".to_owned());
    state.notify(None, "all".to_owned());

    assert_eq!(
        *seen.lock().expect("never poisoned"),
        [
            (
                Some(torchsnap_gadget_services::host_api::views::SessionId(3)),
                "changed".to_owned()
            ),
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

#[test]
fn a_link_that_has_no_lane_yet_says_so() {
    let link = crate::guest_lane::LaneLink::default();

    assert!(!link.notify(None, "too early"));
}
