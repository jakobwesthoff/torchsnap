// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::sql_storage::{BeginMode, SqlHandle};

use super::*;
use crate::describe::MAX_INDEX_CHARS;
use crate::history;
use crate::test_support::*;

fn entries(db: &SqlHandle) -> i64 {
    number(db, "SELECT count(*) FROM clipboard_entries")
}

fn index_text(db: &SqlHandle) -> String {
    column(db, "SELECT index_text FROM clipboard_entries").remove(0)
}

fn title(db: &SqlHandle) -> String {
    column(db, "SELECT title FROM clipboard_entries").remove(0)
}

#[test]
fn equal_contents_in_any_order_are_one_entry() {
    let db = database();
    let html = || content(ClipFormat::Html, b"<b>apple</b>");

    let first = copy(&db, NOW, &[text("apple"), html()]);
    let second = copy(&db, NOW, &[html(), text("apple")]);

    assert_eq!(first, second);
    assert_eq!(entries(&db), 1);
}

#[test]
fn the_same_bytes_under_another_format_are_another_entry() {
    let db = database();

    let plain = copy_text(&db, NOW, "apple");
    let markup = copy(&db, NOW, &[content(ClipFormat::Html, b"apple")]);

    assert_ne!(plain, markup);
    assert_eq!(entries(&db), 2);
}

#[test]
fn the_entry_holds_what_the_description_makes_of_the_copy() {
    let db = database();

    record(&db, &[text("an  apple\n")], Some("org.example.Editor"), NOW)
        .expect("the copy is recorded");

    let entry = history::entry(&db, &newest(&db))
        .expect("loads")
        .expect("the entry exists");
    assert_eq!(
        column(&db, "SELECT title FROM clipboard_entries"),
        ["an apple"]
    );
    assert_eq!(entry.primary_format, ClipFormat::Text);
    assert_eq!(entry.copied_at, NOW);
    assert_eq!(
        column(&db, "SELECT source_app FROM clipboard_entries"),
        ["org.example.Editor"]
    );
    assert_eq!(entry.formats, [(ClipFormat::Text, 10)]);
    assert_eq!(index_text(&db), "an apple ");
}

#[test]
fn an_id_is_128_bits_of_the_hash_in_hex() {
    let db = database();

    let id = copy_text(&db, NOW, "apple");

    assert_eq!(id.len(), 32, "{id}");
    assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()), "{id}");
}

#[test]
fn long_text_is_cut_to_the_display_maximum_and_kept_whole() {
    let db = database();
    let long = "abcdefghij".repeat(13_000);

    let id = copy_text(&db, NOW, &long);

    assert_eq!(index_text(&db).chars().count(), MAX_INDEX_CHARS);
    assert_eq!(blob_of(&db, &id, ClipFormat::Text), Some(long.into_bytes()));
}

#[test]
fn a_character_cut_by_the_read_limit_does_not_reach_the_index() {
    let db = database();
    // The first byte shifts every four-byte character after it, so the
    // 512,000th byte falls inside one.
    let long = format!("a{}", "𝔘".repeat(130_000));

    copy_text(&db, NOW, &long);

    let indexed = index_text(&db);
    assert_eq!(indexed.chars().count(), MAX_INDEX_CHARS);
    // A cut character would end the text, as itself or as a separator.
    assert!(indexed.ends_with('𝔘'));
}

#[test]
fn only_the_start_of_long_markup_is_indexed() {
    let db = database();
    let html = format!("<p>early</p><!--{}--><p>late</p>", " ".repeat(512_000));

    copy(&db, NOW, &[content(ClipFormat::Html, html.as_bytes())]);

    assert!(index_text(&db).contains("early"));
    assert!(!index_text(&db).contains("late"));
}

#[test]
fn bytes_that_are_no_utf8_separate_words_in_the_index_and_are_kept() {
    let db = database();

    let id = copy(&db, NOW, &[content(ClipFormat::Text, b"ap\xffle")]);

    assert_eq!(index_text(&db), "ap le");
    assert_eq!(
        blob_of(&db, &id, ClipFormat::Text).as_deref(),
        Some(&b"ap\xffle"[..])
    );
}

#[test]
fn a_list_of_files_is_split_at_its_nul_bytes() {
    let db = database();

    copy(
        &db,
        NOW,
        &[content(ClipFormat::Files, b"/tmp/a.txt\0/home/b.txt")],
    );

    assert_eq!(title(&db), "2 files: a.txt, b.txt");
}

#[test]
fn an_image_is_titled_by_the_size_in_its_header() {
    let db = database();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02".to_vec();
    png.extend_from_slice(&[0; 100]);

    copy(&db, NOW, &[content(ClipFormat::Image, &png)]);

    assert_eq!(title(&db), "Image (3×2)");
}

#[test]
fn a_copy_that_cannot_be_read_stores_nothing() {
    let db = database();
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    transaction
        .put_blob("source", &Blob::from_bytes(b"apple"))
        .expect("store the source");
    transaction.commit().expect("commit");
    let source = db.open_blob("source").expect("open").expect("the blob");
    let transaction = db.begin(BeginMode::Immediate).expect("begin");
    transaction.delete_blob("source").expect("delete");
    transaction.commit().expect("commit");

    let error = record(&db, &[ClipItem::new(ClipFormat::Text, source)], None, NOW)
        .expect_err("the content is gone");

    assert!(error.starts_with("read the copy: "), "{error}");
    assert_eq!(entries(&db), 0);
}
