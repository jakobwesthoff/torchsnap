// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use torchsnap_gadget_sdk::images::ImageFormat;

use torchsnap_gadget_sdk::clipboard::ClipFormat;
use torchsnap_gadget_sdk::sql_storage::{self, SqlHandle};
use torchsnap_gadget_sdk::testing::{self, Fakes, TestGadget, TestSession};
use torchsnap_gadget_ui::ui::{Primitive, Size};

use super::*;
use crate::test_support::{content, copy, copy_text, injected};
use crate::{CLEAR_ACTION, Msg};

/// A time the tests copy at.
const COPIED: i64 = 1_793_527_200;

fn started() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let gadget = testing::start::<ClipboardGadget>().expect("the gadget starts");
    (gadget, sql_storage::connection())
}

fn open(gadget: &TestGadget<ClipboardGadget>) -> TestSession<StatisticsView> {
    testing::open::<StatisticsView>(gadget, OpenRequest::new("")).expect("the view opens")
}

fn of(formats: &[(Kind, u64)], bytes: u64) -> Statistics {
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
        &[(Kind::Text, 5), (Kind::Image, 7), (Kind::Files, 1)],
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
    let labels: Vec<String> = rows(&of(&[(Kind::Rtf, 2), (Kind::Html, 2)], 0))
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
    copy(
        &db,
        COPIED,
        &[content(ClipFormat::Image(ImageFormat::Png), b"png")],
    );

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

/// How high the statistics block is drawn: its rows of fixed height, one
/// under the other in the column of labels.
fn block_height(tree: &Primitive<String>) -> f32 {
    let Primitive::Div(columns) = tree else {
        panic!("the statistics are two columns, got {tree:?}");
    };
    let Primitive::Div(labels) = &columns.children[0] else {
        panic!("a column of labels, got {:?}", columns.children);
    };
    labels
        .children
        .iter()
        .map(|cell| match cell {
            Primitive::Div(cell) => match cell.sizing.size.height {
                Size::Points(points) => points,
                other => panic!("a row of fixed height, got {other:?}"),
            },
            other => panic!("a row, got {other:?}"),
        })
        .sum()
}

/// The height the clean-up line asks for at least.
fn kept_height(tree: &Primitive<String>) -> Size {
    let Primitive::Div(line) = tree else {
        panic!("the spinner and its line, got {tree:?}");
    };
    line.sizing.min.height
}

/// Asks for "Clear history", which starts a clean-up.
fn start_clean_up(gadget: &mut TestGadget<ClipboardGadget>) {
    let action = GadgetEvent::SettingsAction(CLEAR_ACTION.to_owned());
    drop(testing::update(gadget, action));
}

/// The settings page would otherwise move under the pointer.
#[test]
fn the_clean_up_line_keeps_the_height_of_the_statistics_it_replaces() {
    let formats = [ClipFormat::Text, ClipFormat::Html, ClipFormat::Rtf];
    for used in [0, formats.len()] {
        let (mut gadget, db) = started();
        for format in &formats[..used] {
            copy(&db, COPIED, &[content(format.clone(), b"apple")]);
        }
        let mut session = open(&gadget);
        let height = block_height(session.tree());

        start_clean_up(&mut gadget);
        drop(session.notify(&Changed));
        assert_eq!(kept_height(session.tree()), Size::Points(height), "{used}");

        // Another change while it still runs.
        drop(session.notify(&Changed));
        assert_eq!(kept_height(session.tree()), Size::Points(height), "{used}");
    }
}

#[test]
fn a_clean_up_with_no_statistics_before_it_takes_the_height_of_its_line() {
    let (mut gadget, db) = started();
    copy_text(&db, COPIED, "apple");
    let mut session = open(&gadget);

    // "Clear history" fails, and its error stands where the statistics were.
    start_clean_up(&mut gadget);
    drop(session.notify(&Changed));
    Fakes::current().fail_sql_after(0, injected());
    drop(testing::update(&mut gadget, GadgetEvent::Msg(Msg::Expire)));
    drop(session.notify(&Changed));
    assert!(matches!(session.tree(), Primitive::Text(_)));

    start_clean_up(&mut gadget);
    drop(session.notify(&Changed));
    assert_eq!(kept_height(session.tree()), Size::Auto);
    assert_eq!(kept_height(open(&gadget).tree()), Size::Auto);
}
