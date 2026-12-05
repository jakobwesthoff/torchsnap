// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Launcher Visibility Handlers
//
// JSON-RPC methods for controlling the launcher window:
// show, hide, toggle, and dismiss. The host carries them out.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

fn ok() -> Value {
    serde_json::json!({ "ok": true })
}

/// Make the launcher visible.
pub struct ShowHandler;

impl Handler for ShowHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        host.show()?;
        Ok(ok())
    }
}

/// Hide the launcher without resetting state.
pub struct HideHandler;

impl Handler for HideHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        host.hide()?;
        Ok(ok())
    }
}

/// Toggle launcher visibility.
pub struct ToggleHandler;

impl Handler for ToggleHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        host.toggle()?;
        Ok(ok())
    }
}

/// Reset the launcher's state and hide it.
pub struct DismissHandler;

impl Handler for DismissHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        host.dismiss()?;
        Ok(ok())
    }
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
mod tests;
