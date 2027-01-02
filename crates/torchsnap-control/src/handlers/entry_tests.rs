// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::host::RunReport;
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

// =========================================================
// run
// =========================================================

#[test]
fn run_hands_on_the_entry_and_the_slot() {
    let host = MockControlHost::default();

    for params in [
        json!({"source": "notes", "id": "groceries", "slot": "delete"}),
        json!({"gadget_id": "calculator", "view": "result", "slot": "copy"}),
    ] {
        RunHandler.handle(params, &host).expect("runs");
    }

    assert_eq!(
        host.calls(),
        vec![
            "run row notes/groceries delete",
            "run inline calculator/result copy"
        ]
    );
}

#[test]
fn run_reports_what_became_of_the_action() {
    for (report, json) in [
        (RunReport::KeptOpen, json!({"outcome": "kept_open"})),
        (RunReport::Dismissed, json!({"outcome": "dismissed"})),
        (
            RunReport::OpenView {
                view: "history".to_string(),
            },
            json!({"outcome": "open_view", "view": "history"}),
        ),
        (
            RunReport::Failed {
                message: "Could not change the network: no token".to_string(),
            },
            json!({"outcome": "failed", "message": "Could not change the network: no token"}),
        ),
        (
            RunReport::WaitsForConfirmation,
            json!({"outcome": "waits_for_confirmation"}),
        ),
    ] {
        let host = MockControlHost::default();
        *host.run_report.lock().expect("not poisoned") = Some(report);

        let answer = RunHandler
            .handle(
                json!({"source": "notes", "id": "groceries", "slot": "primary"}),
                &host,
            )
            .expect("answers");

        assert_eq!(answer, json);
    }
}

#[test]
fn run_without_one_whole_name_reaches_no_host() {
    for mut params in nameless() {
        if let Some(fields) = params.as_object_mut() {
            fields.insert("slot".to_string(), json!("primary"));
        }
        let host = MockControlHost::default();

        let error = RunHandler
            .handle(params.clone(), &host)
            .expect_err("no entry is named");

        assert_eq!(error.code(), -1, "{params}");
        assert!(
            error
                .message()
                .starts_with("Could not run the entry: name a row by"),
            "{params}: {error}"
        );
        assert!(host.calls().is_empty(), "{params}");
    }
}

#[test]
fn run_without_a_slot_reaches_no_host() {
    for params in [
        json!({"source": "notes", "id": "groceries"}),
        json!({"source": "notes", "id": "groceries", "slot": 1}),
    ] {
        let host = MockControlHost::default();

        let error = RunHandler
            .handle(params.clone(), &host)
            .expect_err("no slot is named");

        assert_eq!(error.code(), -1, "{params}");
        assert_eq!(
            error.message(),
            "Could not run the entry: the parameter 'slot' (string) is missing",
            "{params}"
        );
        assert!(host.calls().is_empty(), "{params}");
    }
}

#[test]
fn run_answers_with_the_error_of_the_host() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Unanswered {
        message: "no answer".to_string(),
    });

    let error = RunHandler
        .handle(
            json!({"source": "notes", "id": "groceries", "slot": "primary"}),
            &host,
        )
        .expect_err("the host gave up");

    assert_eq!((error.code(), error.message()), (-4, "no answer"));
}
