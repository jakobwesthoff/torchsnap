// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::blobs::{Blob, BlobError};
use crate::testing::host::blobs::{Blob as FakeBlob, BlobError as WitBlobError, Content};
use crate::torchsnap::host::clipboard::ClipboardError as Wit;
use std::rc::Rc;

#[test]
fn each_case_of_the_host_error_arrives_as_its_own() {
    assert_eq!(
        ClipboardError::from(Wit::Denied("no".into())),
        ClipboardError::Denied("no".into())
    );
    assert_eq!(
        ClipboardError::from(Wit::Other("busy".into())),
        ClipboardError::Other("busy".into())
    );
}

#[test]
fn the_error_says_what_the_host_said() {
    assert_eq!(ClipboardError::Other("busy".into()).to_string(), "busy");
    assert_eq!(
        ClipboardError::Denied("later".into()).to_string(),
        "the clipboard write is not permitted: later"
    );
}

fn write_a_text(text: &str) -> Result<(), ClipboardError> {
    write(&[ClipItem::text(text)], WriteMarks::default())
}

#[test]
fn a_write_reaches_the_clipboard_of_the_fakes() {
    let fakes = crate::testing::fakes();
    write_a_text("copied").expect("the fake takes it");
    assert_eq!(fakes.clipboard_text().as_deref(), Some("copied"));
}

#[test]
fn a_failing_clipboard_is_an_other_error() {
    let fakes = crate::testing::fakes();
    fakes.fail_clipboard(true);
    assert!(matches!(write_a_text("x"), Err(ClipboardError::Other(_))));
}

#[test]
fn each_format_is_written_and_reads_back() {
    let fakes = crate::testing::fakes();
    let png = b"\x89PNG\r\n\x1a\n";
    let items = [
        ClipItem::text("t"),
        ClipItem::html("h"),
        ClipItem::rtf("r"),
        ClipItem::files(&["/a", "/b"]),
        ClipItem::image(ImageFormat::Png, png),
    ];

    write(&items, WriteMarks::default()).expect("the fake takes it");

    assert_eq!(
        fakes.clipboard_writes()[0].contents,
        [
            (ClipFormat::Text, b"t".to_vec()),
            (ClipFormat::Html, b"h".to_vec()),
            (ClipFormat::Rtf, b"r".to_vec()),
            (ClipFormat::Files, b"/a\0/b".to_vec()),
            (ClipFormat::Image(ImageFormat::Png), png.to_vec()),
        ]
    );
    for (item, text) in items.iter().zip(["t", "h", "r"]) {
        assert_eq!(item.read_text(1).as_deref(), Ok(text));
    }
    assert_eq!(*items[3].format(), ClipFormat::Files);
    assert_eq!(
        items[3].read_paths(),
        Ok(vec!["/a".to_owned(), "/b".to_owned()])
    );
    assert_eq!(items[4].content().size_bytes(), png.len() as u64);
}

#[test]
fn a_text_longer_than_the_gadget_asks_for_is_not_read() {
    let _fakes = crate::testing::fakes();
    let item = ClipItem::text("abc");

    assert_eq!(item.read_text(3).as_deref(), Ok("abc"));
    assert_eq!(item.read_text(2), Err(BlobError::TooLarge(2)));
}

#[test]
fn bytes_that_are_not_utf_8_read_as_neither_text_nor_paths() {
    let _fakes = crate::testing::fakes();
    for format in [ClipFormat::Text, ClipFormat::Files] {
        let item = ClipItem::new(format, Blob::from_bytes(b"/\xff"));
        assert!(matches!(item.read_text(8), Err(BlobError::Other(_))));
        assert!(matches!(item.read_paths(), Err(BlobError::Other(_))));
    }
}

/// The fake refuses what the host refuses, in the host's words.
#[test]
fn a_write_the_host_refuses_is_refused_with_its_text() {
    let fakes = crate::testing::fakes();
    for (contents, why) in [
        (
            vec![ClipItem::text("a"), ClipItem::text("b")],
            "the format text is listed twice",
        ),
        (
            vec![ClipItem::image(ImageFormat::Gif, b"")],
            "the picture is empty",
        ),
        (
            vec![ClipItem::files(&["notes/b"])],
            "the path \"notes/b\" is not absolute",
        ),
        (
            vec![ClipItem::new(ClipFormat::Html, Blob::from_bytes(b"\xff"))],
            "the html is not UTF-8",
        ),
        (Vec::new(), "the copy has no content"),
        // The host names the same one.
        (
            vec![
                ClipItem::image(ImageFormat::Gif, b""),
                ClipItem::new(ClipFormat::Text, Blob::from_bytes(b"\xff")),
            ],
            "the picture is empty",
        ),
    ] {
        assert_eq!(
            write(&contents, WriteMarks::default()),
            Err(ClipboardError::Other(why.to_owned()))
        );
    }
    assert!(fakes.clipboard_writes().is_empty());
}

/// What one read of a blob gives.
type Read = fn() -> Result<Vec<u8>, WitBlobError>;

/// A blob of one byte whose read gives what the test chose.
struct Answers(Read);

impl Content for Answers {
    fn size_bytes(&self) -> u64 {
        1
    }

    fn read_at(&self, _: u64, _: usize) -> Result<Vec<u8>, WitBlobError> {
        (self.0)()
    }
}

#[test]
fn a_blob_that_cannot_be_read_is_not_written() {
    let fakes = crate::testing::fakes();
    let cases: [(Read, &str); 3] = [
        (
            || Err(WitBlobError::Gone),
            "the content can no longer be read",
        ),
        (
            || Err(WitBlobError::Other("disk on fire".to_owned())),
            "disk on fire",
        ),
        (|| Ok(Vec::new()), "the content ends before its size"),
    ];
    for (read, why) in cases {
        let content = Blob {
            inner: FakeBlob::shared(std::rc::Rc::new(Answers(read))),
        };

        let written = write(
            &[ClipItem::new(ClipFormat::Text, content)],
            WriteMarks::default(),
        );

        assert_eq!(written, Err(ClipboardError::Other(why.to_owned())));
    }
    assert!(fakes.clipboard_writes().is_empty());
}

#[test]
fn a_list_of_files_longer_than_its_bound_is_not_read() {
    let _fakes = crate::testing::fakes();
    let bound = torchsnap_gadget_ui::limits::MAX_FILE_LIST_BYTES;
    // A blob that says how long it is and fails when it is read, so no list
    // of that length is built.
    let list = |bytes: u64| {
        let content = FakeBlob::shared(Rc::new(Unreadable(bytes)));
        ClipItem::new(ClipFormat::Files, Blob { inner: content })
    };

    assert_eq!(
        list(bound).read_paths(),
        Err(BlobError::Other("read".to_owned()))
    );
    assert_eq!(
        list(bound + 1).read_paths(),
        Err(BlobError::TooLarge(bound))
    );
}

struct Unreadable(u64);

impl Content for Unreadable {
    fn size_bytes(&self) -> u64 {
        self.0
    }

    fn read_at(&self, _offset: u64, _max_bytes: usize) -> Result<Vec<u8>, WitBlobError> {
        Err(WitBlobError::Other("read".to_owned()))
    }
}

#[test]
fn each_mark_converts_both_ways() {
    for (own_write, concealed) in [(false, false), (true, false), (false, true)] {
        let marks = WriteMarks {
            own_write,
            concealed,
        };
        let raw = crate::torchsnap::host::clipboard::WriteMarks::from(marks.clone());
        assert_eq!((raw.own_write, raw.concealed), (own_write, concealed));
        assert_eq!(WriteMarks::from(raw), marks);
    }
}

#[test]
fn a_write_keeps_its_formats_and_marks_together() {
    let fakes = crate::testing::fakes();
    let contents = [ClipItem::html("<b>x</b>"), ClipItem::text("x")];
    let marks = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };
    write(&contents, marks.clone()).expect("the fake takes it");
    let writes = fakes.clipboard_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0].contents,
        [
            (ClipFormat::Html, b"<b>x</b>".to_vec()),
            (ClipFormat::Text, b"x".to_vec()),
        ]
    );
    assert_eq!(writes[0].marks, marks);
    assert_eq!(fakes.clipboard_text().as_deref(), Some("x"));
}

#[test]
fn a_text_is_written_without_a_mark() {
    let fakes = crate::testing::fakes();
    write_a_text("x").expect("the fake takes it");
    let writes = fakes.clipboard_writes();
    assert_eq!(writes[0].contents, [(ClipFormat::Text, b"x".to_vec())]);
    assert_eq!(writes[0].marks, WriteMarks::default());
}

#[test]
fn a_write_without_a_text_leaves_no_text_on_the_clipboard() {
    let fakes = crate::testing::fakes();
    write_a_text("old").expect("the fake takes it");
    write(&[ClipItem::files(&["/a"])], WriteMarks::default()).expect("the fake takes it");
    assert_eq!(fakes.clipboard_text(), None);
}
