// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Logging host import
//
// The guest's `logging.log` lands in the console collector with the
// gadget id, the origin `Guest` and the operation of the host call
// that is running the guest. A gadget passes no ids.
// =========================================================

use std::time::Duration;

use crate::console::{Level, Value};
use crate::wasm::bindings;

use super::super::GadgetState;

type WitLevel = bindings::torchsnap::gadget::logging::Level;
type WitValue = bindings::torchsnap::gadget::logging::Value;

fn level(level: WitLevel) -> Level {
    match level {
        WitLevel::Trace => Level::Trace,
        WitLevel::Debug => Level::Debug,
        WitLevel::Info => Level::Info,
        WitLevel::Warn => Level::Warn,
        WitLevel::Error => Level::Error,
    }
}

fn value(value: WitValue) -> Value {
    match value {
        WitValue::Text(text) => Value::Text(text),
        WitValue::Int(n) => Value::Int(n),
        WitValue::Float(x) => Value::Float(x),
        WitValue::Flag(b) => Value::Flag(b),
        WitValue::Duration(micros) => Value::Duration(Duration::from_micros(micros)),
    }
}

impl bindings::torchsnap::gadget::logging::Host for GadgetState {
    fn enabled(&mut self, wit_level: WitLevel) -> bool {
        self.console
            .collector()
            .wants_guest_record(level(wit_level))
    }

    fn log(
        &mut self,
        wit_level: WitLevel,
        message: String,
        fields: Vec<bindings::torchsnap::gadget::logging::Field>,
        duration: Option<u64>,
    ) {
        let fields = fields
            .into_iter()
            .map(|field| (field.key, value(field.value)))
            .collect();
        self.console.collector().record_guest(
            &self.gadget_id,
            self.current_op,
            level(wit_level),
            message,
            fields,
            duration.map(Duration::from_micros),
        );
    }
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::gadget::logging::{Field, Host};

    use super::*;
    use crate::console::{Collector, Origin};

    fn state_with(collector: &Collector) -> GadgetState {
        GadgetState {
            gadget_id: "hello-world".into(),
            console: collector.log().for_gadget("hello-world"),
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
                    value: WitValue::Duration(1500),
                },
            ],
            Some(2_500),
        );
        let held = collector.records();
        let record = held.last().expect("record");
        assert_eq!(record.origin, Origin::Guest);
        assert_eq!(record.level, Level::Warn);
        assert_eq!(record.gadget.as_deref(), Some("hello-world"));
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
        assert!(collector.set_guest_file_mirror(|_, _, _| {}));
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
}
