// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// View Trace Handler
//
// Reports the steps a gadget view's round trip recorded after the
// client's cursor. The host keeps the ring; this handler reads the
// cursor out of the params and shapes the answer.
// =========================================================

use serde_json::Value;

use crate::handler::{ControlError, Handler};
use crate::host::ControlHost;

pub struct ViewTraceHandler;

impl Handler for ViewTraceHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let since = match params.get("since") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_u64().ok_or_else(|| ControlError::InvalidState {
                message: "parameter 'since' must be a non-negative integer".to_string(),
            })?),
        };
        let answer = host.view_trace(since)?;
        Ok(serde_json::to_value(answer).expect("a view trace answer serializes"))
    }
}

#[cfg(test)]
#[path = "view_trace_tests.rs"]
mod tests;
