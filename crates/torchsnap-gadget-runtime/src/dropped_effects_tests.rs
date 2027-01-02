// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::console::{Level, Value};

#[test]
fn dropped_messages_write_one_warn_with_the_first_text_and_no_secret_of_a_url() {
    let (console, collector) = collecting_console();

    record_dropped(
        &console.for_gadget("gadget-a"),
        "a background call",
        NO_MEANING,
        &[
            Effect::Fail("No answer from https://host.test/a?key=s3cret".into()),
            Effect::Fail("again".into()),
        ],
    );

    let records: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.gadget.as_deref() == Some("gadget-a"))
        .map(|record| (record.level, record.message.clone(), record.fields.clone()))
        .collect();
    assert_eq!(
        records,
        [(
            Level::Warn,
            "Dropped the fail effect of a background call, 2 in all: they have no \
             meaning there. It said: No answer from https://host.test/a"
                .to_owned(),
            vec![
                ("effect".to_owned(), Value::Text("fail".to_owned())),
                ("count".to_owned(), Value::Int(2)),
                (
                    "text".to_owned(),
                    Value::Text("No answer from https://host.test/a".to_owned())
                ),
            ]
        )]
    );
}

#[test]
fn dropped_effects_write_one_warn_per_kind_with_the_count() {
    let (console, collector) = collecting_console();

    record_dropped(
        &console.for_gadget("gadget-a"),
        "a background call",
        NO_MEANING,
        &[Effect::Dismiss, Effect::CloseView, Effect::Dismiss],
    );

    // The collector writes a record of its own as it is turned on.
    let records: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.gadget.as_deref() == Some("gadget-a"))
        .map(|record| {
            assert_eq!(record.level, Level::Warn);
            assert_eq!(record.target, "gadget.effect");
            (record.message.clone(), record.fields.clone())
        })
        .collect();
    let line = |count: i64, name: &str| {
        (
            format!(
                "Dropped the {name} effect of a background call, {count} in all: \
                 they have no meaning there"
            ),
            vec![
                ("effect".to_owned(), Value::Text(name.to_owned())),
                ("count".to_owned(), Value::Int(count)),
            ],
        )
    };
    assert_eq!(records, [line(2, "dismiss"), line(1, "close-view")]);
}
