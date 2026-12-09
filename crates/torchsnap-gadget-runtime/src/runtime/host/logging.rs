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

use crate::bindings;
use torchsnap_base::console::{Level, Value};

use super::super::GadgetState;

type WitLevel = bindings::torchsnap::host::logging::Level;
type WitValue = bindings::torchsnap::host::logging::Value;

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
        WitValue::DurationUs(micros) => Value::Duration(Duration::from_micros(micros)),
    }
}

impl bindings::torchsnap::host::logging::Host for GadgetState {
    fn enabled(&mut self, wit_level: WitLevel) -> bool {
        self.console
            .collector()
            .wants_guest_record(level(wit_level))
    }

    fn log(
        &mut self,
        wit_level: WitLevel,
        message: String,
        fields: Vec<bindings::torchsnap::host::logging::Field>,
        duration: Option<u64>,
    ) {
        let fields = fields
            .into_iter()
            .map(|field| (field.key, value(field.value)))
            .collect();
        self.console.collector().record_guest(
            self.gadget_id.as_str(),
            self.current_op,
            level(wit_level),
            message,
            fields,
            duration.map(Duration::from_micros),
        );
    }
}

#[cfg(test)]
#[path = "logging_tests.rs"]
mod tests;
