// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::handler::ControlError;
use crate::handlers;
use crate::host::testing::MockControlHost;

fn registry() -> HandlerRegistry {
    let mut registry = HandlerRegistry::new();
    handlers::register_all(&mut registry);
    registry
}

fn dispatch(line: &str, host: &MockControlHost) -> Value {
    process_request(line, &registry(), host)
}

#[test]
fn every_method_of_the_api_is_registered() {
    let registry = registry();

    for method in [
        "show",
        "hide",
        "toggle",
        "dismiss",
        "query",
        "key",
        "select",
        "run",
        "status",
        "windows",
        "info",
        "snapshot",
        "view.trace",
        "window.open",
        "window.close",
        "window.snapshot",
        "window.screenshot",
    ] {
        assert!(registry.get(method).is_some(), "{method}");
    }
}

#[test]
fn a_known_method_answers_with_its_result_and_the_request_id() {
    let host = MockControlHost::default();

    let response = dispatch(r#"{"jsonrpc":"2.0","id":7,"method":"toggle"}"#, &host);

    assert_eq!(
        response,
        json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": true}})
    );
    assert_eq!(host.calls(), vec!["toggle"]);
}

#[test]
fn params_reach_the_handler() {
    let host = MockControlHost::default();

    dispatch(
        r#"{"jsonrpc":"2.0","id":1,"method":"query","params":{"text":"Safari"}}"#,
        &host,
    );

    assert_eq!(host.calls(), vec!["set_query Safari"]);
}

#[test]
fn a_handler_error_becomes_an_error_object_with_its_code() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Internal {
        message: "boom".to_string(),
    });

    let response = dispatch(r#"{"jsonrpc":"2.0","id":2,"method":"show"}"#, &host);

    assert_eq!(
        response,
        json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -3, "message": "boom"}})
    );
}

#[test]
fn text_that_is_not_json_is_a_parse_error_with_a_null_id() {
    let response = dispatch("not json", &MockControlHost::default());

    assert_eq!(
        response,
        json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})
    );
}

#[test]
fn a_request_without_a_method_is_invalid_and_keeps_its_id() {
    let response = dispatch(r#"{"jsonrpc":"2.0","id":3}"#, &MockControlHost::default());

    assert_eq!(response["id"], 3);
    assert_eq!(response["error"]["code"], -32600);
}

#[test]
fn a_method_only_the_host_knows_is_answered_by_the_host() {
    let host = MockControlHost::default();
    *host.extra.lock().expect("not poisoned") =
        Some(("update.status".to_string(), json!({"phase": "idle"})));

    let response = dispatch(
        r#"{"jsonrpc":"2.0","id":5,"method":"update.status","params":{"a":1}}"#,
        &host,
    );

    assert_eq!(
        response,
        json!({"jsonrpc": "2.0", "id": 5, "result": {"phase": "idle"}})
    );
    assert_eq!(host.calls(), vec![r#"command update.status {"a":1}"#]);
}

#[test]
fn a_built_in_method_wins_over_a_host_method_of_the_same_name() {
    let host = MockControlHost::default();
    *host.extra.lock().expect("not poisoned") = Some(("toggle".to_string(), json!("host")));

    dispatch(r#"{"jsonrpc":"2.0","id":6,"method":"toggle"}"#, &host);

    assert_eq!(host.calls(), vec!["toggle"]);
}

#[test]
fn an_unknown_method_is_not_found() {
    let host = MockControlHost::default();

    let response = dispatch(r#"{"jsonrpc":"2.0","id":4,"method":"explode"}"#, &host);

    assert_eq!(response["error"]["code"], -32601);
    assert_eq!(response["error"]["message"], "Method not found: explode");
    assert!(host.calls().is_empty());
}
