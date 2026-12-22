// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::torchsnap::host::clipboard::ClipboardError as Wit;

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

#[test]
fn a_write_reaches_the_clipboard_of_the_fakes() {
    let fakes = crate::testing::fakes();
    write_text("copied").expect("the fake takes it");
    assert_eq!(fakes.clipboard_text().as_deref(), Some("copied"));
}

#[test]
fn a_failing_clipboard_is_an_other_error() {
    let fakes = crate::testing::fakes();
    fakes.fail_clipboard(true);
    assert!(matches!(write_text("x"), Err(ClipboardError::Other(_))));
}

#[test]
fn each_format_converts_both_ways() {
    use crate::torchsnap::host::clipboard::ClipContent as Raw;
    let cases = [
        (ClipContent::Text("t".into()), Raw::Text("t".into())),
        (ClipContent::Html("h".into()), Raw::Html("h".into())),
        (ClipContent::Rtf("r".into()), Raw::Rtf("r".into())),
        (
            ClipContent::Files(vec!["/a".into(), "/b".into()]),
            Raw::Files(vec!["/a".into(), "/b".into()]),
        ),
        (ClipContent::Image(vec![1, 2]), Raw::Image(vec![1, 2])),
    ];
    for (content, raw) in cases {
        assert_eq!(
            format!("{:?}", Raw::from(content.clone())),
            format!("{raw:?}")
        );
        assert_eq!(ClipContent::from(raw), content);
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
    let contents = vec![
        ClipContent::Html("<b>x</b>".into()),
        ClipContent::Text("x".into()),
    ];
    let marks = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };
    write(contents.clone(), marks.clone()).expect("the fake takes it");
    let writes = fakes.clipboard_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].contents, contents);
    assert_eq!(writes[0].marks, marks);
    assert_eq!(fakes.clipboard_text().as_deref(), Some("x"));
}

#[test]
fn a_text_is_written_without_a_mark() {
    let fakes = crate::testing::fakes();
    write_text("x").expect("the fake takes it");
    let writes = fakes.clipboard_writes();
    assert_eq!(writes[0].contents, [ClipContent::Text("x".into())]);
    assert_eq!(writes[0].marks, WriteMarks::default());
}

#[test]
fn a_write_without_a_text_leaves_no_text_on_the_clipboard() {
    let fakes = crate::testing::fakes();
    write_text("old").expect("the fake takes it");
    write(
        vec![ClipContent::Files(vec!["/a".into()])],
        WriteMarks::default(),
    )
    .expect("the fake takes it");
    assert_eq!(fakes.clipboard_text(), None);
}
