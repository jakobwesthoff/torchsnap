// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_sdk::blobs::Blob;
use torchsnap_gadget_sdk::images::ImageFormat;
use torchsnap_gadget_sdk::logging::{Level, field};
use torchsnap_gadget_sdk::sql_storage::{BeginMode, SqlHandle};
use torchsnap_gadget_sdk::testing::Fakes;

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
    assert_eq!(entry.primary_format, Kind::Text);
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

/// A copy of a picture Torchsnap can read, 3 by 2 pixels.
fn readable(format: ImageFormat, bytes: &[u8]) -> ClipItem {
    Fakes::current().set_image_info(bytes, picture_info(3, 2));
    content(ClipFormat::Image(format), bytes)
}

/// Records a copy and returns the entry that needs a preview.
fn to_preview(db: &SqlHandle, contents: &[ClipItem]) -> Option<String> {
    record(db, contents, None, NOW).expect("the copy is recorded")
}

#[test]
fn an_image_is_titled_by_its_size_and_needs_a_preview() {
    let db = database();

    let wanted = to_preview(&db, &[readable(ImageFormat::Jpeg, b"photo")]);

    assert_eq!(wanted, Some(newest(&db)));
    assert_eq!(title(&db), "Image (3×2)");
}

/// A picture copied from a web page comes with a text.
#[test]
fn a_picture_with_a_text_needs_a_preview_too() {
    let db = database();
    let copied = || {
        [
            content(ClipFormat::Text, b"caption"),
            readable(ImageFormat::Png, b"photo"),
        ]
    };

    let wanted = to_preview(&db, &copied());
    let again = to_preview(&db, &copied());

    let id = newest(&db);
    assert_eq!((wanted, again), (Some(id.clone()), Some(id)));
    assert_eq!(title(&db), "caption");
}

#[test]
fn a_picture_that_cannot_be_read_needs_no_preview() {
    let db = database();
    let heic = ClipFormat::Image(ImageFormat::Other("image/heic".to_owned()));

    let wanted = to_preview(&db, &[content(heic.clone(), b"photo")]);
    let again = to_preview(&db, &[content(heic, b"photo")]);

    assert_eq!((wanted, again), (None, None));
    assert_eq!(title(&db), "Image (HEIC)");
}

#[test]
fn files_with_a_picture_need_no_preview() {
    let db = database();
    let copied = || {
        [
            content(ClipFormat::Files, b"/tmp/a.png"),
            readable(ImageFormat::Png, b"icon"),
        ]
    };

    let wanted = to_preview(&db, &copied());
    let again = to_preview(&db, &copied());

    assert_eq!((wanted, again), (None, None));
}

#[test]
fn a_picture_copied_again_needs_a_preview_only_while_it_has_none() {
    let db = database();
    let copied = || [readable(ImageFormat::Png, b"photo")];
    let id = to_preview(&db, &copied()).expect("a new picture");

    assert_eq!(to_preview(&db, &copied()), Some(id.clone()));

    history::insert_preview(&db, &id, &Blob::from_bytes(b"small")).expect("stored");
    assert_eq!(to_preview(&db, &copied()), None);
}

#[test]
fn the_same_bytes_under_another_picture_format_are_another_entry() {
    let db = database();

    let png = copy(&db, NOW, &[readable(ImageFormat::Png, b"photo")]);
    let jpeg = copy(&db, NOW, &[readable(ImageFormat::Jpeg, b"photo")]);

    assert_ne!(png, jpeg);
    assert_eq!(entries(&db), 2);
}

#[test]
fn a_part_with_another_picture_format_is_an_entry_of_its_own() {
    let db = database();
    copy(
        &db,
        NOW,
        &[text("apple"), readable(ImageFormat::Png, b"photo")],
    );

    copy(&db, NOW, &[readable(ImageFormat::Jpeg, b"photo")]);
    assert_eq!(entries(&db), 2);

    // A part in the newest entry's own format is left out.
    copy(
        &db,
        NOW,
        &[text("pear"), readable(ImageFormat::Png, b"other")],
    );
    let wanted = to_preview(&db, &[readable(ImageFormat::Png, b"other")]);
    assert_eq!(wanted, None);
    assert_eq!(entries(&db), 3);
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

// =========================================================
// A part of the newest entry
// =========================================================

/// The entries, newest first, each with its time and app.
fn listed(db: &SqlHandle) -> Vec<String> {
    column(
        db,
        "SELECT title || ' ' || primary_format || ' ' || copied_at || ' ' || coalesce(source_app, '-')
         FROM clipboard_entries ORDER BY seq DESC",
    )
}

fn html(markup: &str) -> ClipItem {
    content(ClipFormat::Html, markup.as_bytes())
}

/// A desktop can take the clipboard over when the app a copy came from
/// closes, and offer only a part of the copy.
#[test]
fn a_copy_of_a_part_of_the_newest_entry_changes_nothing() {
    let image = || content(ClipFormat::Image(ImageFormat::Png), b"png");
    let parts: [&[ClipItem]; 3] = [&[text("apple")], &[image()], &[image(), html("<img>")]];
    for part in parts {
        let db = database();
        let whole = [text("apple"), html("<img>"), image()];
        record(&db, &whole, Some("org.example.Editor"), NOW).expect("records");
        let before = listed(&db);

        record(&db, part, Some("org.example.Desktop"), NOW + 9).expect("records");

        assert_eq!(listed(&db), before);
    }
}

#[test]
fn a_part_of_the_newest_entry_leaves_an_older_entry_of_its_content_where_it_is() {
    let db = database();
    copy_text(&db, NOW, "apple");
    copy(&db, NOW + 1, &[text("apple"), html("<b>apple</b>")]);
    let before = listed(&db);

    record(&db, &[text("apple")], None, NOW + 9).expect("records");

    assert_eq!(listed(&db), before);
}

#[test]
fn a_copy_that_differs_from_the_newest_entry_is_recorded() {
    let others: [&[ClipItem]; 5] = [
        // Other bytes of the same length.
        &[text("grape")],
        // Another length.
        &[text("apples")],
        // One format of the newest entry and one it does not have.
        &[text("apple"), content(ClipFormat::Rtf, b"{apple}")],
        // The bytes of one format under another.
        &[content(ClipFormat::Rtf, b"apple")],
        // The same first format and other bytes of the same length in the
        // second.
        &[text("apple"), html("<i>apple</i>")],
    ];
    for (case, other) in others.into_iter().enumerate() {
        let db = database();
        copy(&db, NOW, &[text("apple"), html("<b>apple</b>")]);

        record(&db, other, None, NOW + 1).expect("records");

        assert_eq!(entries(&db), 2, "case {case}");
    }
}

#[test]
fn only_the_newest_entry_takes_a_part_of_itself_in() {
    let db = database();
    copy(&db, NOW, &[text("apple"), html("<b>apple</b>")]);
    copy_text(&db, NOW + 1, "banana");

    copy_text(&db, NOW + 2, "apple");

    assert_eq!(entries(&db), 3);
}

#[test]
fn blobs_are_compared_to_their_last_byte_in_parts() {
    let same = |left: &[u8], right: &[u8]| {
        same_bytes(&Blob::from_bytes(left), &Blob::from_bytes(right), 4).expect("reads")
    };

    assert!(same(b"", b""));
    assert!(same(b"apple pie", b"apple pie"));
    assert!(!same(b"apple pie", b"apple pif"));
    assert!(!same(b"apple pie", b"apple pi"));
    assert!(!same(b"apple pi", b"apple pie"));
    assert!(!same(b"appl", b"apple"));
}

#[test]
fn what_came_of_a_copy_is_recorded_without_its_content() {
    let db = database();
    let both = || [text("apple"), content(ClipFormat::Html, b"<b>apple</b>")];
    let recorded = |copied: &[ClipItem]| {
        record(&db, copied, Some("org.example.Editor"), NOW).expect("the copy is recorded");
        Fakes::current()
            .take_logs()
            .into_iter()
            .map(|log| (log.level, log.message, log.fields))
            .collect::<Vec<_>>()
    };
    let debug = |message: &str, formats: &str| {
        vec![(
            Level::Debug,
            message.to_owned(),
            vec![
                field("formats", &formats),
                field("source_app", &"org.example.Editor"),
            ],
        )]
    };

    assert_eq!(recorded(&both()), debug("Stored the copy", "text, html"));
    assert_eq!(
        recorded(&both()),
        debug(
            "Moved the copy to the front: the history holds it already",
            "text, html"
        )
    );
    assert_eq!(
        recorded(&[text("apple")]),
        debug(
            "Left out the copy: it is a part of the newest entry",
            "text"
        )
    );
}
