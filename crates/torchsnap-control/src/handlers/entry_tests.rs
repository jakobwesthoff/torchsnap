// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::host::testing::MockControlHost;

/// Requests that name no entry, or two.
fn nameless() -> Vec<Value> {
    vec![
        Value::Null,
        json!({}),
        json!({"source": "notes"}),
        json!({"id": "groceries"}),
        json!({"source": "notes", "id": 7}),
        json!({"gadget_id": "calculator"}),
        json!({"source": "notes", "view": "result"}),
        json!({"source": "notes", "id": "groceries", "gadget_id": "calculator", "view": "result"}),
    ]
}

// =========================================================
// select
// =========================================================

#[test]
fn select_names_a_row_by_its_source_and_id() {
    let host = MockControlHost::default();

    let answer = SelectHandler
        .handle(json!({"source": "notes", "id": "groceries"}), &host)
        .expect("selects");

    assert_eq!(answer, json!({"ok": true}));
    assert_eq!(host.calls(), vec!["select row notes/groceries"]);
}

#[test]
fn select_names_the_inline_view_by_its_gadget_and_key() {
    let host = MockControlHost::default();

    SelectHandler
        .handle(json!({"gadget_id": "calculator", "view": "result"}), &host)
        .expect("selects");

    assert_eq!(host.calls(), vec!["select inline calculator/result"]);
}

#[test]
fn select_without_one_whole_name_reaches_no_host() {
    for params in nameless() {
        let host = MockControlHost::default();

        let error = SelectHandler
            .handle(params.clone(), &host)
            .expect_err("no entry is named");

        assert_eq!(error.code(), -1, "{params}");
        assert!(
            error
                .message()
                .starts_with("Could not select the entry: name a row by"),
            "{params}: {error}"
        );
        assert!(host.calls().is_empty(), "{params}");
    }
}

#[test]
fn select_refuses_a_text_that_is_no_gadget_id() {
    let host = MockControlHost::default();

    let error = SelectHandler
        .handle(json!({"source": "No Gadget!", "id": "x"}), &host)
        .expect_err("the source is no gadget id");

    assert_eq!(error.code(), -1);
    assert!(
        error.message().starts_with("Could not select the entry: "),
        "{error}"
    );
    assert!(host.calls().is_empty());
}

#[test]
fn select_answers_with_the_error_of_the_host() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::InvalidState {
        message: "Could not select the entry: it is not in the launcher".to_string(),
    });

    let error = SelectHandler
        .handle(json!({"source": "notes", "id": "groceries"}), &host)
        .expect_err("the host refused");

    assert_eq!(
        error.message(),
        "Could not select the entry: it is not in the launcher"
    );
}
