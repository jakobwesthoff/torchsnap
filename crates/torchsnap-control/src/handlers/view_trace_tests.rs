// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;
use crate::host::testing::MockControlHost;
use crate::view_trace::{Answer, Detail, Event, Step};

fn event(seq: u64, step: Step, detail: Detail) -> Event {
    Event {
        seq,
        at_us: seq * 100,
        step,
        version: detail.version,
        query: detail.query,
        total: detail.total,
        sent: detail.sent,
        first: detail.first,
        count: detail.count,
    }
}

#[test]
fn the_answer_is_the_hosts_trace_in_wire_shape() {
    let host = MockControlHost::default();
    *host.view_trace.lock().expect("not poisoned") = Some(Answer {
        events: vec![
            event(
                8,
                Step::QuerySent,
                Detail {
                    query: Some(":kiss".into()),
                    ..Detail::default()
                },
            ),
            event(
                9,
                Step::TreeReceived,
                Detail {
                    version: Some(3),
                    total: Some(120),
                    sent: Some(48),
                    ..Detail::default()
                },
            ),
        ],
        next: 9,
        dropped: 2,
    });

    let answer = ViewTraceHandler
        .handle(json!({"since": 5}), &host)
        .expect("host answers");

    assert_eq!(
        answer,
        json!({
            "events": [
                {"seq": 8, "at_us": 800, "step": "query_sent", "query": ":kiss"},
                {"seq": 9, "at_us": 900, "step": "tree_received",
                 "version": 3, "total": 120, "sent": 48},
            ],
            "next": 9,
            "dropped": 2,
        })
    );
    assert_eq!(host.calls(), vec!["view_trace Some(5)"]);
}

#[test]
fn without_a_cursor_the_host_is_asked_from_the_start() {
    for params in [Value::Null, json!({}), json!({"since": null})] {
        let host = MockControlHost::default();

        ViewTraceHandler
            .handle(params, &host)
            .expect("host answers");

        assert_eq!(host.calls(), vec!["view_trace None"]);
    }
}

#[test]
fn a_cursor_that_is_no_count_is_refused_before_the_host_is_asked() {
    for since in [json!("5"), json!(-1), json!(1.5), json!(true)] {
        let host = MockControlHost::default();

        let error = ViewTraceHandler
            .handle(json!({"since": since}), &host)
            .expect_err("since is a non-negative integer");

        assert_eq!(error.code(), -1);
        assert_eq!(
            error.message(),
            "parameter 'since' must be a non-negative integer"
        );
        assert!(host.calls().is_empty());
    }
}

#[test]
fn a_host_that_cannot_answer_fails_the_method() {
    let host = MockControlHost::default();
    *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::InvalidState {
        message: "the cursor is ahead".to_string(),
    });

    let error = ViewTraceHandler
        .handle(Value::Null, &host)
        .expect_err("the host refuses");

    assert_eq!(error.code(), -1);
    assert_eq!(error.message(), "the cursor is ahead");
}
