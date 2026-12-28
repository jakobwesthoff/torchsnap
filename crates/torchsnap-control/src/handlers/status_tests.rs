// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host::StatusReport;
use crate::host::testing::MockControlHost;

#[test]
fn status_field_names() {
    let host = MockControlHost::default();
    *host.status.lock().expect("not poisoned") = Some(StatusReport {
        visible: true,
        focused: false,
        ready: true,
    });

    assert_eq!(
        StatusHandler.handle(Value::Null, &host).expect("answers"),
        serde_json::json!({
            "visible": true,
            "focused": false,
            "ready": true,
        })
    );
}

#[test]
fn status_adds_the_shown_count_when_the_host_counts() {
    let host = MockControlHost::default();
    *host.shown.lock().expect("not poisoned") = Some(3);

    let answer = StatusHandler.handle(Value::Null, &host).expect("answers");

    assert_eq!(answer["shown_count"], 3);
}

#[test]
fn status_has_no_shown_count_when_the_host_does_not_count() {
    let answer = StatusHandler
        .handle(Value::Null, &MockControlHost::default())
        .expect("answers");

    assert!(answer.get("shown_count").is_none(), "{answer}");
}

#[test]
fn a_host_error_fails_the_method() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Internal {
        message: "dispatch to main thread".to_string(),
    });

    let error = StatusHandler
        .handle(Value::Null, &host)
        .expect_err("host fails");

    assert_eq!(error.code(), -3);
}
