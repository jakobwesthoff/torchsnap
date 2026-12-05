// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::control::host::testing::MockControlHost;

#[test]
fn open_hands_the_id_and_params_to_the_host() {
    let host = MockControlHost::default();

    let answer = OpenHandler
        .handle(
            json!({"id": "settings", "params": {"section": "gadgets"}}),
            &host,
        )
        .expect("opens");

    assert_eq!(answer, json!({"ok": true}));
    assert_eq!(
        host.calls(),
        vec![r#"window_open settings {"section":"gadgets"}"#]
    );
}

#[test]
fn open_without_params_passes_none() {
    let host = MockControlHost::default();

    OpenHandler
        .handle(json!({"id": "update"}), &host)
        .expect("opens");

    assert_eq!(host.calls(), vec!["window_open update none"]);
}

#[test]
fn close_reports_whether_the_window_closed() {
    let host = MockControlHost::default();
    host.close_answers.lock().expect("not poisoned").push(false);

    let answer = CloseHandler
        .handle(json!({"id": "settings"}), &host)
        .expect("answers");

    assert_eq!(answer, json!({"closed": false}));
    assert_eq!(host.calls(), vec!["window_close settings"]);
}

#[test]
fn snapshot_is_the_hosts_value_unchanged() {
    let host = MockControlHost::default();
    *host.window_snapshot.lock().expect("not poisoned") = Some(json!({"section": "general"}));

    let answer = SnapshotHandler
        .handle(json!({"id": "settings"}), &host)
        .expect("answers");

    assert_eq!(answer, json!({"section": "general"}));
    assert_eq!(host.calls(), vec!["window_snapshot settings"]);
}

#[test]
fn screenshot_names_the_file_it_wrote() {
    let host = MockControlHost::default();

    let answer = ScreenshotHandler
        .handle(json!({"id": "main", "path": "/tmp/launcher.png"}), &host)
        .expect("writes");

    assert_eq!(answer, json!({"path": "/tmp/launcher.png"}));
    assert_eq!(
        host.calls(),
        vec!["window_screenshot main /tmp/launcher.png"]
    );
}

#[test]
fn a_relative_screenshot_path_is_refused_before_the_host_is_asked() {
    let host = MockControlHost::default();

    let error = ScreenshotHandler
        .handle(json!({"id": "main", "path": "launcher.png"}), &host)
        .expect_err("a relative path is ambiguous");

    assert_eq!(error.code(), -1);
    assert!(error.message().contains("absolute"), "{}", error.message());
    assert!(host.calls().is_empty());
}

#[test]
fn every_method_needs_an_id_and_the_screenshot_a_path() {
    let host = MockControlHost::default();
    let handlers: [&dyn Handler; 4] = [
        &OpenHandler,
        &CloseHandler,
        &SnapshotHandler,
        &ScreenshotHandler,
    ];

    for handler in handlers {
        for params in [Value::Null, json!({}), json!({"id": 3}), json!({"id": ""})] {
            let error = handler
                .handle(params, &host)
                .expect_err("the id is required");
            assert_eq!(error.code(), -1);
        }
    }
    let error = ScreenshotHandler
        .handle(json!({"id": "main"}), &host)
        .expect_err("the path is required");
    assert!(error.message().contains("path"), "{}", error.message());
    assert!(host.calls().is_empty());
}

#[test]
fn a_host_error_reaches_the_client() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::InvalidState {
        message: "the window is not open".to_string(),
    });

    let error = SnapshotHandler
        .handle(json!({"id": "settings"}), &host)
        .expect_err("host fails");

    assert_eq!(error.message(), "the window is not open");
}
