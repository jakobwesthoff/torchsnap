// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::host::testing::MockControlHost;

#[test]
fn the_key_reaches_the_host_as_it_was_written() {
    let host = MockControlHost::default();

    let answer = KeyHandler
        .handle(json!({"key": "cmd-enter"}), &host)
        .expect("presses");

    assert_eq!(answer, json!({"ok": true}));
    assert_eq!(host.calls(), vec!["press_key cmd-enter"]);
}

#[test]
fn a_call_without_a_key_presses_nothing() {
    for params in [
        Value::Null,
        json!({}),
        json!({"key": 7}),
        json!({"key": ""}),
    ] {
        let host = MockControlHost::default();

        let error = KeyHandler
            .handle(params.clone(), &host)
            .expect_err("no key is named");

        assert_eq!(error.code(), -1, "{params}");
        assert_eq!(
            error.message(),
            "Could not press the key: the parameter 'key' (string) is missing",
            "{params}"
        );
        assert!(host.calls().is_empty(), "{params}");
    }
}

#[test]
fn an_error_of_the_host_is_the_answer() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::InvalidState {
        message: "Could not press 'escape': the launcher is not open".to_string(),
    });

    let error = KeyHandler
        .handle(json!({"key": "escape"}), &host)
        .expect_err("the host refused");

    assert_eq!(error.code(), -1);
    assert_eq!(
        error.message(),
        "Could not press 'escape': the launcher is not open"
    );
}
