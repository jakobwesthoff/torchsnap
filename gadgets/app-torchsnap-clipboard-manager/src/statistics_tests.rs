// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;

use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing::{self, TestGadget, TestSession};
use torchsnap_gadget_ui::ui::Primitive;

use super::*;
use crate::test_support::{content, copy, copy_text};

/// A time the tests copy at.
const COPIED: i64 = 1_793_527_200;

fn started() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let gadget = testing::start::<ClipboardGadget>().expect("the gadget starts");
    (gadget, sql_storage::connection())
}

fn open(gadget: &TestGadget<ClipboardGadget>) -> TestSession<StatisticsView> {
    testing::open::<StatisticsView>(gadget, OpenRequest::new("")).expect("the view opens")
}

fn of(formats: &[(ClipFormat, u64)], bytes: u64) -> Statistics {
    Statistics {
        total_entries: formats.iter().map(|(_, count)| count).sum(),
        entries_by_format: formats.iter().copied().collect::<HashMap<_, _>>(),
        total_size_bytes: bytes,
    }
}

fn rows(statistics: &Statistics) -> Vec<(String, String)> {
    facts(statistics)
        .into_iter()
        .map(|fact| match fact.value {
            ui::FactValue::Text(value) => (fact.label.into_string(), value.into_string()),
            ui::FactValue::Time { .. } => panic!("the statistics are texts"),
        })
        .collect()
}

fn row(label: &str, value: &str) -> (String, String) {
    (label.to_owned(), value.to_owned())
}

/// The statistics block of these rows as the host takes it.
fn block(rows: &[(&str, &str)]) -> Primitive<String> {
    let facts = rows
        .iter()
        .map(|(label, value)| ui::Fact {
            label: ui::Line::sanitized(label),
            value: ui::FactValue::Text(ui::Line::sanitized(value)),
        })
        .collect();
    ui::facts(ui::Facts {
        size: ui::STATS_TEXT_SIZE,
        ..ui::Facts::new(facts)
    })
}

#[test]
fn stats_list_the_total_then_the_formats_by_count_then_the_storage() {
    let reply = rows(&of(
        &[
            (ClipFormat::Text, 5),
            (ClipFormat::Image, 7),
            (ClipFormat::Files, 1),
        ],
        3 * 1024 * 1024,
    ));
    assert_eq!(
        reply,
        [
            row("Total entries", "13"),
            row("Images", "7"),
            row("Text", "5"),
            row("Files", "1"),
            row("Storage used", "3.0 MB"),
        ]
    );
}

#[test]
fn formats_of_equal_count_keep_a_fixed_order() {
    let labels: Vec<String> = rows(&of(&[(ClipFormat::Rtf, 2), (ClipFormat::Html, 2)], 0))
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(
        labels,
        ["Total entries", "HTML", "Rich Text", "Storage used"]
    );
}

#[test]
fn sizes_scale_from_bytes_to_gigabytes() {
    let storage = |bytes| rows(&of(&[], bytes)).pop().expect("a storage row").1;
    assert_eq!(storage(512), "512 B");
    assert_eq!(storage(1536), "1.5 KB");
    assert_eq!(storage(5 * 1024 * 1024 * 1024), "5.0 GB");
}

#[test]
fn the_view_shows_the_statistics_of_the_history_in_the_statistics_size() {
    let (gadget, db) = started();
    copy_text(&db, COPIED, "apple");
    copy_text(&db, COPIED, "banana");
    copy(&db, COPIED, &[content(ClipFormat::Image, b"png")]);

    let session = open(&gadget);

    assert_eq!(
        session.tree(),
        &block(&[
            ("Total entries", "3"),
            ("Text", "2"),
            ("Images", "1"),
            ("Storage used", "14 B"),
        ])
    );
}

#[test]
fn a_change_reads_the_statistics_again() {
    let (gadget, db) = started();
    let mut session = open(&gadget);
    copy_text(&db, COPIED, "apple");

    drop(session.notify(&Changed));

    assert_eq!(
        session.tree(),
        &block(&[
            ("Total entries", "1"),
            ("Text", "1"),
            ("Storage used", "5 B"),
        ])
    );
}

#[test]
fn statistics_that_cannot_be_read_show_the_error() {
    let (gadget, db) = started();
    db.execute("DROP TABLE clipboard_content", &[])
        .expect("drop the table");

    let session = open(&gadget);

    let Primitive::Text(text) = session.tree() else {
        panic!("one line of text, got {:?}", session.tree());
    };
    assert!(
        text.text
            .as_str()
            .starts_with("Reading the statistics failed: sum the size of the content: "),
        "{:?}",
        text.text
    );
}
