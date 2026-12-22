// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The write conversion needs no pasteboard, so these tests leave what
// the user copied alone.

use super::*;

fn own_write() -> WriteMarks {
    WriteMarks {
        own_write: true,
        ..WriteMarks::default()
    }
}

#[test]
fn files_are_written_as_their_path_strings_in_order() {
    let files = ClipContent::Files(vec![PathBuf::from("/a b"), PathBuf::from("/c")]);
    assert!(matches!(
        pasteboard_content(files),
        Some(ClipboardContent::Files(paths)) if paths == ["/a b", "/c"]
    ));
}

#[test]
fn an_image_that_does_not_decode_is_left_out_and_the_rest_written() {
    let written = pasteboard_contents(
        vec![
            ClipContent::Image(b"GIF89a".to_vec()),
            ClipContent::Text("x".to_owned()),
        ],
        &WriteMarks::default(),
    )
    .expect("the text is left");
    assert!(matches!(
        &written[..],
        [ClipboardContent::Text(text)] if text == "x"
    ));
}

/// Marks alone would clear the pasteboard and report a paste.
#[test]
fn a_write_with_no_content_left_is_nothing_to_write_whatever_its_marks() {
    assert!(matches!(
        pasteboard_contents(vec![ClipContent::Image(b"GIF89a".to_vec())], &own_write()),
        Err(ClipboardError::NothingToWrite)
    ));
    assert!(matches!(
        pasteboard_contents(Vec::new(), &own_write()),
        Err(ClipboardError::NothingToWrite)
    ));
}

#[test]
fn the_marks_follow_the_content() {
    let written = pasteboard_contents(vec![ClipContent::Text("x".to_owned())], &own_write())
        .expect("the text is written");
    assert!(matches!(
        &written[..],
        [ClipboardContent::Text(_), ClipboardContent::Other(mark, data)]
            if mark == "app.torchsnap.clipboard-self-write" && data.is_empty()
    ));
}

#[test]
fn files_are_sorted_behind_the_other_contents_and_the_marks() {
    let written = pasteboard_contents(
        vec![
            ClipContent::Files(vec![PathBuf::from("/a")]),
            ClipContent::Text("a".to_owned()),
        ],
        &own_write(),
    )
    .expect("both are written");
    assert!(matches!(
        &written[..],
        [
            ClipboardContent::Text(_),
            ClipboardContent::Other(..),
            ClipboardContent::Files(_)
        ]
    ));
}
