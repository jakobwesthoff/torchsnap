// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host::WindowInfo;
use crate::host::testing::MockControlHost;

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

#[test]
fn a_host_that_cannot_list_answers_its_error() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Unanswered {
        message: "no answer".into(),
    });

    let error = WindowsHandler
        .handle(Value::Null, &host)
        .expect_err("the host fails");

    assert!(
        matches!(&error, ControlError::Unanswered { message } if message == "no answer"),
        "{error:?}"
    );
}
