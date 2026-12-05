// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `window.open`, `window.close`, `window.snapshot` and
//! `window.screenshot`: the methods that name a window by its id.

use std::path::Path;

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

fn invalid(message: String) -> ControlError {
    ControlError::InvalidState { message }
}

/// The `id` every window method takes.
fn window_id(params: &Value) -> Result<&str, ControlError> {
    params
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("missing required parameter 'id' (string)".to_string()))
}

pub struct OpenHandler;

impl Handler for OpenHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let id = window_id(&params)?;
        host.window_open(id, params.get("params"))?;
        Ok(serde_json::json!({ "ok": true }))
    }
}

pub struct CloseHandler;

impl Handler for CloseHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let closed = host.window_close(window_id(&params)?)?;
        Ok(serde_json::json!({ "closed": closed }))
    }
}

pub struct SnapshotHandler;

impl Handler for SnapshotHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        host.window_snapshot(window_id(&params)?)
    }
}

pub struct ScreenshotHandler;

impl Handler for ScreenshotHandler {
    fn handle(&self, params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let id = window_id(&params)?;
        let path = params
            .get("path")
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
            .ok_or_else(|| invalid("missing required parameter 'path' (string)".to_string()))?;
        // The host writes the file in its own working directory, which a
        // client does not know, so only an absolute path names one place.
        if !Path::new(path).is_absolute() {
            return Err(invalid(format!("'path' must be absolute, got {path}")));
        }
        host.window_screenshot(id, Path::new(path))?;
        Ok(serde_json::json!({ "path": path }))
    }
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
