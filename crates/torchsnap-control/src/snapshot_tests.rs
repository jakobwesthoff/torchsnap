// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

#[test]
fn a_view_reports_its_title_in_camel_case() {
    let view = SnapshotView {
        gadget_id: gid("app-torchsnap-calculator"),
        view: "result".into(),
        title: Some("4".into()),
    };
    assert_eq!(
        serde_json::to_value(&view).expect("a view serializes"),
        serde_json::json!({"gadget_id": "app-torchsnap-calculator", "view": "result", "title": "4"})
    );
}

#[test]
fn a_view_from_a_host_that_sends_no_title_reads_as_none() {
    let view: SnapshotView =
        serde_json::from_value(serde_json::json!({"gadget_id": "g", "view": "v"}))
            .expect("a view without a title deserializes");
    assert_eq!(view.title, None);
}

/// A snapshot names gadgets by ids the host holds, so one that breaks the
/// id rule is refused as a whole.
#[test]
fn a_view_with_a_gadget_id_that_breaks_the_id_rule_is_refused() {
    let refused = serde_json::from_value::<SnapshotView>(
        serde_json::json!({"gadget_id": "Not An Id", "view": "v"}),
    )
    .expect_err("an invalid gadget id");
    assert!(refused.to_string().contains("Not An Id"), "{refused}");
}

#[test]
fn an_entry_keeps_the_free_text_of_its_item_id() {
    let entry: SnapshotEntry = serde_json::from_value(serde_json::json!({
        "source": "app-torchsnap-launcher", "id": "/Applications/My App.app", "title": "My App",
        "subtitle": null
    }))
    .expect("an entry deserializes");
    assert_eq!(entry.source, gid("app-torchsnap-launcher"));
    assert_eq!(entry.id, "/Applications/My App.app");
}
