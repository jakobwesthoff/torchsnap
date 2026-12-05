// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Status Handler
//
// Reports the launcher state the host knows without building a
// snapshot: whether the launcher is visible and focused, whether it
// can be driven, and where it was placed. Query text and the selected
// result need `snapshot`.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct StatusHandler;

impl Handler for StatusHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let report = host.status()?;
        let mut answer = serde_json::to_value(report).expect("a status report serializes");
        // The count is not a field of `StatusReport`, so a host that does
        // not count leaves `shownCount` out.
        if let (Some(count), Some(fields)) = (host.shown_count(), answer.as_object_mut()) {
            fields.insert("shownCount".to_string(), Value::from(count));
        }
        Ok(answer)
    }
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
