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
    fn enabled(&mut self) -> bool {
        self.console.enabled() || self.console.collector().mirrors_guest_records()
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

    #[test]
    fn enabled_follows_the_collector_and_a_guest_call_while_off_stores_nothing() {
        let collector = Collector::new(false);
        let mut state = state_with(&collector);
        // A build that mirrors guest records to stderr wants every
        // record, since the gadget formats only what the host asks for.
        assert_eq!(state.enabled(), cfg!(debug_assertions));
        state.log(WitLevel::Error, "dropped".into(), vec![], None);
        assert_eq!(collector.len(), 0);
        collector.set_enabled(true);
        assert!(state.enabled());
    }
}
