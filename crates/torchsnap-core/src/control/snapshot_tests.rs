// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_view_reports_its_title_in_camel_case() {
    let view = SnapshotView {
        gadget_id: "calculator".into(),
        view: "result".into(),
        title: Some("4".into()),
    };
    assert_eq!(
        serde_json::to_value(&view).expect("a view serializes"),
        serde_json::json!({"gadgetId": "calculator", "view": "result", "title": "4"})
    );
}

#[test]
fn a_view_from_a_host_that_sends_no_title_reads_as_none() {
    let view: SnapshotView =
        serde_json::from_value(serde_json::json!({"gadgetId": "g", "view": "v"}))
            .expect("a view without a title deserializes");
    assert_eq!(view.title, None);
}
