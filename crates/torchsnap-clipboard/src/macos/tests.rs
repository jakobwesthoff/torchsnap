// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The write conversion needs no pasteboard, so these tests leave what
// the user copied alone.

use super::*;
use clipboard_rs::RustImageData;
use image::DynamicImage;

/// What the fake pasteboard holds in place of an image.
#[derive(Clone, Copy)]
enum FakeImage {
    Pixels(u32, u32),
    Empty,
}

/// A pasteboard that offers the text and the image it is given.
#[derive(Default)]
struct FakePasteboard {
    text: Option<&'static str>,
    image: Option<FakeImage>,
}

fn unsupported<T>() -> clipboard_rs::Result<T> {
    Err("not supported by the fake pasteboard".into())
}

impl clipboard_rs::Clipboard for FakePasteboard {
    fn available_formats(&self) -> clipboard_rs::Result<Vec<String>> {
        unsupported()
    }

    fn has(&self, format: ContentFormat) -> bool {
        match format {
            ContentFormat::Text => self.text.is_some(),
            ContentFormat::Image => self.image.is_some(),
            _ => false,
        }
    }

    fn clear(&self) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn get_buffer(&self, _format: &str) -> clipboard_rs::Result<Vec<u8>> {
        unsupported()
    }

    fn get_text(&self) -> clipboard_rs::Result<String> {
        self.text.map(str::to_owned).ok_or_else(|| "no text".into())
    }

    fn get_rich_text(&self) -> clipboard_rs::Result<String> {
        unsupported()
    }

    fn get_html(&self) -> clipboard_rs::Result<String> {
        unsupported()
    }

    fn get_image(&self) -> clipboard_rs::Result<RustImageData> {
        match self.image {
            Some(FakeImage::Pixels(width, height)) => Ok(RustImageData::from_dynamic_image(
                DynamicImage::new_rgba8(width, height),
            )),
            Some(FakeImage::Empty) => Ok(RustImageData::empty()),
            None => Err("no image".into()),
        }
    }

    fn get_files(&self) -> clipboard_rs::Result<Vec<String>> {
        unsupported()
    }

    fn get(&self, _formats: &[ContentFormat]) -> clipboard_rs::Result<Vec<ClipboardContent>> {
        unsupported()
    }

    fn set_buffer(&self, _format: &str, _buffer: Vec<u8>) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set_text(&self, _text: String) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set_rich_text(&self, _text: String) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set_html(&self, _html: String) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set_image(&self, _image: RustImageData) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set_files(&self, _files: Vec<String>) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set(&self, _contents: Vec<ClipboardContent>) -> clipboard_rs::Result<()> {
        unsupported()
    }
}

#[test]
fn empty_text_is_skipped_and_the_image_is_read() {
    let contents = read_contents(&FakePasteboard {
        text: Some(""),
        image: Some(FakeImage::Pixels(3, 2)),
    });

    assert!(
        matches!(&contents[..], [ClipContent::Image(_)]),
        "{contents:?}"
    );
}

#[test]
fn an_empty_image_is_not_read() {
    let contents = read_contents(&FakePasteboard {
        image: Some(FakeImage::Empty),
        ..FakePasteboard::default()
    });

    assert!(contents.is_empty(), "{contents:?}");
}

#[test]
fn an_empty_pasteboard_has_no_contents() {
    assert!(read_contents(&FakePasteboard::default()).is_empty());
}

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
