// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::images::ImageFormat;
use crate::limits::MAX_FILE_LIST_BYTES;

type Queue = CopyQueue<&'static str, &'static str>;

fn both() -> BTreeSet<&'static str> {
    BTreeSet::from(["a", "b"])
}

fn only(subscriber: &'static str) -> BTreeSet<&'static str> {
    BTreeSet::from([subscriber])
}

#[test]
fn file_paths_are_separated_by_a_nul_byte() {
    assert_eq!(encode_paths(&["/a b", "/ü"]), "/a b\0/ü".as_bytes());
    assert_eq!(encode_paths(&["/a"]), b"/a");
}

#[test]
fn a_copy_stays_until_the_last_subscriber_has_taken_it() {
    let mut queue = Queue::default();
    queue.push("first", 1, both());

    assert_eq!(queue.take(&"a"), Some("first"));
    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"b"), Some("first"));
    assert_eq!(queue.len(), 0);
}

#[test]
fn copies_are_taken_oldest_first() {
    let mut queue = Queue::default();
    queue.push("first", 1, only("a"));
    queue.push("second", 1, only("a"));

    assert_eq!(queue.take(&"a"), Some("first"));
    assert_eq!(queue.take(&"a"), Some("second"));
    assert_eq!(queue.take(&"a"), None);
}

#[test]
fn a_copy_nobody_needs_is_not_kept() {
    let mut queue = Queue::default();
    queue.push("unheard", 1, BTreeSet::new());

    assert_eq!(queue.len(), 0);
}

#[test]
fn a_settled_copy_is_gone_and_a_newer_one_stays() {
    let mut queue = Queue::default();
    let first = queue.push("first", 1, only("a")).number;
    queue.push("second", 1, only("a"));

    queue.settle(&"a", first);

    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"a"), Some("second"));
}

#[test]
fn settling_for_one_subscriber_keeps_the_copy_for_the_other() {
    let mut queue = Queue::default();
    let number = queue.push("first", 1, both()).number;

    queue.settle(&"a", number);

    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.take(&"b"), Some("first"));
}

#[test]
fn a_subscriber_that_leaves_frees_what_only_it_needed() {
    let mut queue = Queue::default();
    queue.push("shared", 1, both());
    queue.push("its own", 1, only("a"));

    queue.leave(&"a");

    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take(&"a"), None);
    assert_eq!(queue.take(&"b"), Some("shared"));
}

const BOUND: u64 = MAX_CHANGE_BYTES;

#[test]
fn copies_of_exactly_the_bound_all_stay() {
    let mut queue = Queue::default();
    queue.push("half", BOUND / 2, only("a"));
    let pushed = queue.push("other half", BOUND / 2, only("a"));

    assert!(pushed.missed_by.is_empty());
    assert_eq!(queue.len(), 2);
}

#[test]
fn too_many_bytes_drop_as_many_of_the_oldest_as_needed() {
    let mut queue = Queue::default();
    queue.push("first", BOUND / 4, both());
    queue.push("second", BOUND / 4, both());
    queue.push("third", BOUND / 4, only("a"));
    assert_eq!(queue.take(&"a"), Some("first"));

    let pushed = queue.push("large", BOUND / 2 + 1, only("a"));

    // The first had been taken by `a`, so only `b` misses it.
    assert_eq!(pushed.missed_by, [only("b"), both()]);
    assert_eq!(queue.take(&"a"), Some("third"));
    assert_eq!(queue.take(&"a"), Some("large"));
    assert_eq!(queue.take(&"b"), None);
}

#[test]
fn a_newest_copy_that_fills_the_bound_alone_stays() {
    let mut queue = Queue::default();
    queue.push("small", 1, only("a"));
    let pushed = queue.push("whole", BOUND, only("a"));

    assert_eq!(pushed.missed_by, [only("a")]);
    assert_eq!(queue.take(&"a"), Some("whole"));
}

#[test]
fn many_small_copies_all_stay() {
    let mut queue = Queue::default();
    for _ in 0..1000 {
        queue.push("small", 1, only("a"));
    }

    assert_eq!(queue.len(), 1000);
}

#[test]
fn numbers_grow_also_after_the_queue_was_empty() {
    let mut queue = Queue::default();
    let first = queue.push("first", 1, only("a")).number;
    queue.take(&"a");
    let second = queue.push("second", 1, only("a")).number;
    let unheard = queue.push("unheard", 1, BTreeSet::new()).number;

    assert!(first < second && second < unheard);
}

#[test]
fn a_list_of_files_decodes_to_the_paths_it_was_written_from() {
    for paths in [&[][..], &["/a"], &["/a", "/b c"]] {
        assert_eq!(decode_paths(&encode_paths(paths)), Ok(paths.to_vec()));
    }
    assert_eq!(
        decode_paths(b"/a\0\xff"),
        Err(ContentError::NotUtf8(ClipFormat::Files))
    );
}

#[test]
fn a_text_is_utf_8() {
    for format in [ClipFormat::Text, ClipFormat::Html, ClipFormat::Rtf] {
        assert_eq!(check(&format, "ä".as_bytes()), Ok(()));
        assert_eq!(check(&format, b""), Ok(()));
        assert_eq!(check(&format, b"\xff"), Err(ContentError::NotUtf8(format)));
    }
}

#[test]
fn files_are_absolute_paths_in_utf_8() {
    let absolute = std::env::temp_dir().join("a");
    let absolute = absolute.to_str().expect("UTF-8");
    assert_eq!(check(&ClipFormat::Files, absolute.as_bytes()), Ok(()));
    assert_eq!(check(&ClipFormat::Files, b""), Ok(()));
    assert_eq!(
        check(&ClipFormat::Files, &encode_paths(&[absolute, "notes/b"])),
        Err(ContentError::RelativePath("notes/b".to_owned()))
    );
    assert_eq!(
        check(&ClipFormat::Files, b"/\xff"),
        Err(ContentError::NotUtf8(ClipFormat::Files))
    );
}

#[test]
fn a_picture_needs_content_and_no_signature() {
    let jpeg = ClipFormat::Image(ImageFormat::Jpeg);

    assert_eq!(check(&jpeg, b"\xff\xd8\xff"), Ok(()));
    assert_eq!(check(&jpeg, b""), Err(ContentError::EmptyImage));
    // The host does not look into the bytes, so they need not be of the
    // format.
    let png = ClipFormat::Image(ImageFormat::Png);
    assert_eq!(check(&png, b"GIF89a"), Ok(()));
}

#[test]
fn a_type_name_of_up_to_255_bytes_is_taken() {
    let named = |length| ClipFormat::Image(ImageFormat::Other("a".repeat(length)));

    assert_eq!(check(&named(255), b"x"), Ok(()));
    assert_eq!(check(&named(256), b"x"), Err(ContentError::TypeNameTooLong));
}

#[test]
fn the_refusals_say_what_is_wrong() {
    assert_eq!(ContentError::EmptyImage.to_string(), "the picture is empty");
    assert_eq!(
        ContentError::RelativePath("a.txt".to_owned()).to_string(),
        "the path \"a.txt\" is not absolute"
    );
    assert_eq!(
        ContentError::NotUtf8(ClipFormat::Html).to_string(),
        "the html is not UTF-8"
    );
    assert_eq!(
        ContentError::ListedTwice(ClipFormat::Text).to_string(),
        "the format text is listed twice"
    );
    assert_eq!(
        ContentError::TooLarge.to_string(),
        "the content is larger than 512 MiB together"
    );
    assert_eq!(
        ContentError::FileListTooLarge.to_string(),
        "the list of files is larger than 8 MiB"
    );
    assert_eq!(
        ContentError::NoContent.to_string(),
        "the copy has no content"
    );
}

#[test]
fn each_format_is_listed_at_most_once() {
    use ClipFormat::{Files, Html, Rtf, Text};
    let image = |format| ClipFormat::Image(format);
    let each = [
        (Text, 1),
        (Html, 1),
        (Rtf, 1),
        (Files, 1),
        (image(ImageFormat::Png), 1),
    ];
    assert_eq!(check_list(&each), Ok(()));
    assert_eq!(check_list(&[]), Err(ContentError::NoContent));
    assert_eq!(
        check_list(&[(Text, 1), (Html, 1), (Text, 2)]),
        Err(ContentError::ListedTwice(Text))
    );
    // One picture per copy, whatever the two formats are.
    assert_eq!(
        check_list(&[(image(ImageFormat::Png), 1), (image(ImageFormat::Jpeg), 1)]),
        Err(ContentError::ListedTwice(image(ImageFormat::Jpeg)))
    );
}

#[test]
fn all_formats_together_stay_within_the_bound() {
    use ClipFormat::{Html, Text};
    let half = MAX_CHANGE_BYTES / 2;
    assert_eq!(check_list(&[(Text, MAX_CHANGE_BYTES)]), Ok(()));
    assert_eq!(check_list(&[(Text, half), (Html, half)]), Ok(()));
    assert_eq!(
        check_list(&[(Text, half), (Html, half + 1)]),
        Err(ContentError::TooLarge)
    );
    // Sizes a sum of would wrap.
    assert_eq!(
        check_list(&[(Text, u64::MAX), (Html, 2)]),
        Err(ContentError::TooLarge)
    );
}

#[test]
fn a_list_of_files_has_a_bound_of_its_own() {
    use ClipFormat::{Files, Text};
    assert_eq!(check_list(&[(Files, MAX_FILE_LIST_BYTES)]), Ok(()));
    assert_eq!(
        check_list(&[(Files, MAX_FILE_LIST_BYTES + 1)]),
        Err(ContentError::FileListTooLarge)
    );
    assert_eq!(check_list(&[(Text, MAX_FILE_LIST_BYTES + 1)]), Ok(()));
}
