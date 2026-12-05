// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Windows Handler
//
// Lists the host's open windows with their visibility and focus.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct WindowsHandler;

impl Handler for WindowsHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        Ok(serde_json::json!({ "windows": host.windows() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::host::WindowInfo;
    use crate::control::host::testing::MockControlHost;

    #[test]
    fn windows_serialize_with_these_names() {
        let host = MockControlHost::default();
        host.windows.lock().expect("not poisoned").push(WindowInfo {
            label: "main".into(),
            title: String::new(),
            visible: true,
            focused: false,
        });

        assert_eq!(
            WindowsHandler.handle(Value::Null, &host).expect("answers"),
            serde_json::json!({"windows": [
                {"label": "main", "title": "", "visible": true, "focused": false}
            ]})
        );
    }

    #[test]
    fn no_windows_is_an_empty_list() {
        let host = MockControlHost::default();

        assert_eq!(
            WindowsHandler.handle(Value::Null, &host).expect("answers"),
            serde_json::json!({"windows": []})
        );
    }
}
