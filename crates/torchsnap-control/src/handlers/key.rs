// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `key`: presses a key in the launcher.

use serde_json::Value;

use crate::handler::{ControlError, Handler};
use crate::host::ControlHost;

pub struct KeyHandler;

impl Handler for KeyHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let key = params
            .get("key")
            .and_then(Value::as_str)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| ControlError::InvalidState {
                message: "Could not press the key: the parameter 'key' (string) is missing"
                    .to_string(),
            })?;
        host.press_key(key)?;
        Ok(serde_json::json!({ "ok": true }))
    }
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
