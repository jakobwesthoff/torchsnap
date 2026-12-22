// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::logging::{Field, Host};

use super::*;
use torchsnap_base::console::{Collector, Origin};
use torchsnap_gadget_manifest::test_support::gid;

fn state_with(collector: &Collector) -> GadgetState {
    GadgetState {
        gadget_id: gid("app-torchsnap-hello-world"),
        console: collector.log().for_gadget("app-torchsnap-hello-world"),
        current_op: Some(17),
        ..GadgetState::default_for_test()
    }
}

#[test]
fn a_guest_log_call_stores_a_guest_record_with_the_gadget_the_op_and_typed_fields() {
    let collector = Collector::new(true);
    let mut state = state_with(&collector);
    state.log(
        WitLevel::Warn,
        "Fetch failed".into(),
        vec![
            Field {
                key: "url".into(),
                value: WitValue::Text("https://x".into()),
            },
            Field {
                key: "status".into(),
                value: WitValue::Int(503),
            },
            Field {
                key: "ratio".into(),
                value: WitValue::Float(0.5),
            },
            Field {
                key: "cached".into(),
                value: WitValue::Flag(true),
            },
            Field {
                key: "took".into(),
                value: WitValue::DurationUs(1500),
            },
        ],
        Some(2_500),
    );
    let held = collector.records();
    let record = held.last().expect("record");
    assert_eq!(record.origin, Origin::Guest);
    assert_eq!(record.level, Level::Warn);
    assert_eq!(record.gadget.as_deref(), Some("app-torchsnap-hello-world"));
    assert_eq!(record.op, Some(17));
    assert_eq!(record.message, "Fetch failed");
    assert_eq!(record.duration, Some(Duration::from_micros(2_500)));
    assert_eq!(
        record.fields,
        vec![
            ("url".into(), Value::Text("https://x".into())),
            ("status".into(), Value::Int(503)),
            ("ratio".into(), Value::Float(0.5)),
            ("cached".into(), Value::Flag(true)),
            ("took".into(), Value::Duration(Duration::from_micros(1_500))),
        ]
    );
}

const LEVELS: [WitLevel; 5] = [
    WitLevel::Trace,
    WitLevel::Debug,
    WitLevel::Info,
    WitLevel::Warn,
    WitLevel::Error,
];

fn answers(state: &mut GadgetState) -> [bool; 5] {
    LEVELS.map(|level| state.enabled(level))
}

#[test]
fn a_collecting_console_wants_every_level() {
    let collector = Collector::new(true);
    assert_eq!(answers(&mut state_with(&collector)), [true; 5]);
}

#[test]
fn a_console_that_is_off_wants_only_what_a_mirror_takes() {
    // Debug builds mirror guest records of info and above to
    // stderr, release builds mirror none without a log file.
    let collector = Collector::new(false);
    let expected = if cfg!(debug_assertions) {
        [false, false, true, true, true]
    } else {
        [false; 5]
    };
    assert_eq!(answers(&mut state_with(&collector)), expected);
}

#[test]
fn the_log_file_makes_a_release_console_that_is_off_want_warn_and_error() {
    let collector = Collector::new(false);
    assert!(collector.set_file_mirror(|_| {}));
    let expected = if cfg!(debug_assertions) {
        [false, false, true, true, true]
    } else {
        [false, false, false, true, true]
    };
    assert_eq!(answers(&mut state_with(&collector)), expected);
}

#[test]
fn the_answer_follows_the_console_switch_and_a_call_while_off_stores_nothing() {
    let collector = Collector::new(false);
    let mut state = state_with(&collector);
    assert!(!state.enabled(WitLevel::Trace));
    state.log(WitLevel::Error, "dropped".into(), vec![], None);
    assert_eq!(collector.len(), 0);
    collector.set_enabled(true);
    assert!(state.enabled(WitLevel::Trace));
}
