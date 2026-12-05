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
mod tests {
    use super::*;
    use crate::control::host::testing::MockControlHost;

    fn fail() -> ControlError {
        ControlError::InvalidState {
            message: "not ready".to_string(),
        }
    }

    #[test]
    fn each_method_calls_its_host_method_and_answers_ok() {
        let host = MockControlHost::default();

        for (handler, expected) in [
            (&ShowHandler as &dyn Handler, "show"),
            (&HideHandler, "hide"),
            (&ToggleHandler, "toggle"),
            (&DismissHandler, "dismiss"),
        ] {
            let before = host.calls().len();

            let answer = handler.handle(Value::Null, &host).expect("host succeeds");

            assert_eq!(answer, serde_json::json!({"ok": true}));
            assert_eq!(host.calls()[before..], [expected.to_string()]);
        }
    }

    #[test]
    fn a_host_error_becomes_the_methods_error() {
        let host = MockControlHost::default();
        *host.fail_with.lock().expect("not poisoned") = Some(fail);

        for handler in [
            &ShowHandler as &dyn Handler,
            &HideHandler,
            &ToggleHandler,
            &DismissHandler,
        ] {
            let error = handler
                .handle(Value::Null, &host)
                .expect_err("the host refuses");

            assert_eq!(error.code(), -1);
            assert_eq!(error.message(), "not ready");
        }
    }
}
