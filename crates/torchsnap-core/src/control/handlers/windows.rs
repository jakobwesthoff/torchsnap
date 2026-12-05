// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Windows Handler
//
// Lists every kind of window the host has, open or not, sorted by label,
// with its title, whether it is open and whether it has focus.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct WindowsHandler;

impl Handler for WindowsHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        // The order is part of the API, so it is fixed here for every host
        // instead of left to the order a host happens to enumerate in.
        let mut windows = host.windows();
        windows.sort_by(|a, b| a.label.cmp(&b.label));
        Ok(serde_json::json!({ "windows": windows }))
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
            title: "Torchsnap".into(),
            open: false,
            focused: false,
        });

        assert_eq!(
            WindowsHandler.handle(Value::Null, &host).expect("answers"),
            serde_json::json!({"windows": [
                {"label": "main", "title": "Torchsnap", "open": false, "focused": false}
            ]})
        );
    }

    #[test]
    fn windows_are_listed_sorted_by_label() {
        let host = MockControlHost::default();
        // The hosts list in their own order (the app's registry uses its
        // window ids), the documented answer is ordered by label.
        for label in ["settings", "main", "devtools"] {
            host.windows.lock().expect("not poisoned").push(WindowInfo {
                label: label.into(),
                title: String::new(),
                open: false,
                focused: false,
            });
        }

        let answer = WindowsHandler.handle(Value::Null, &host).expect("answers");

        let labels: Vec<&str> = answer["windows"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|window| window["label"].as_str().expect("a label"))
            .collect();
        assert_eq!(labels, ["devtools", "main", "settings"]);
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
