// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host::testing::MockControlHost;
use crate::snapshot::{LauncherSnapshot, SnapshotEntry};
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn the_answer_is_the_hosts_snapshot_in_wire_shape() {
    let host = MockControlHost::default();
    *host.snapshot.lock().expect("not poisoned") = Some(LauncherSnapshot {
        query: "fire".into(),
        searching: true,
        results: vec![SnapshotEntry {
            source: gid("app-torchsnap-launcher"),
            id: "/Applications/Firefox.app".into(),
            title: "Firefox".into(),
            subtitle: None,
            icon: Some("asset:/cache/icons/firefox.webp".into()),
            actions: vec!["primary".into(), "reveal".into()],
        }],
        selected_index: Some(0),
        inline_view: None,
        inline_view_selected: false,
        gadget_view: None,
        content_visible: true,
        input_focused: false,
    });

    let answer = SnapshotHandler
        .handle(Value::Null, &host)
        .expect("host answers");

    assert_eq!(
        answer,
        serde_json::json!({
            "query": "fire",
            "searching": true,
            "results": [{
                "source": "app-torchsnap-launcher",
                "id": "/Applications/Firefox.app",
                "title": "Firefox",
                "subtitle": null,
                "icon": "asset:/cache/icons/firefox.webp",
                "actions": ["primary", "reveal"],
            }],
            "selected_index": 0,
            "inline_view": null,
            "inline_view_selected": false,
            "gadget_view": null,
            "content_visible": true,
            "input_focused": false,
        })
    );
}

#[test]
fn a_host_that_cannot_answer_fails_the_method() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Unanswered {
        message: "launcher frontend did not answer within 2000 ms".to_string(),
    });

    let error = SnapshotHandler
        .handle(Value::Null, &host)
        .expect_err("no answer");

    assert_eq!(error.code(), -4);
}
