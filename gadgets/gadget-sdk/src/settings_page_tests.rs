// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use serde_json::json;

use super::*;

#[test]
fn an_unknown_item_is_an_error_naming_it() {
    assert_eq!(
        StatsReply::unknown_item("settings_nope"),
        Err("gadget has no statistics: settings_nope".to_string())
    );
}

#[test]
fn stats_encode_as_facts_the_host_takes() {
    let tree = StatsReply::new()
        .row("Total bangs", "1,234")
        .row("Source", "Built-in fallback")
        .into_tree();
    assert_eq!(
        crate::testing::facts_of(&tree).expect("the host takes the stats"),
        [
            ("Total bangs".to_owned(), "1,234".to_owned()),
            ("Source".to_owned(), "Built-in fallback".to_owned())
        ]
    );
}

#[test]
fn stats_rows_serialize_in_the_order_they_were_added() {
    let reply: Value = StatsReply::new()
        .row("Total bangs", "1,234")
        .row("Source", String::from("Built-in fallback"))
        .into();
    assert_eq!(
        reply,
        json!({ "rows": [
            { "label": "Total bangs", "value": "1,234" },
            { "label": "Source", "value": "Built-in fallback" },
        ] })
    );
}

#[test]
fn stats_without_rows_serialize_as_an_empty_list() {
    assert_eq!(Value::from(StatsReply::new()), json!({ "rows": [] }));
}
