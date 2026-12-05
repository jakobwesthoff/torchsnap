// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
