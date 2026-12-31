// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The write conversion needs no pasteboard, so these tests leave what
// the user copied alone.

use super::*;
use crate::ClipFormat;
use clipboard_rs::RustImageData;
use image::DynamicImage;

/// What the fake pasteboard holds in place of an image.
#[derive(Clone, Copy)]
enum FakeImage {
    Pixels(u32, u32),
    Empty,
}

/// A pasteboard that offers what it is given.
#[derive(Default)]
struct FakePasteboard {
    text: Option<&'static str>,
    html: Option<&'static str>,
    rtf: Option<&'static str>,
    files: Option<&'static [&'static str]>,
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
            ContentFormat::Html => self.html.is_some(),
            ContentFormat::Rtf => self.rtf.is_some(),
            ContentFormat::Files => self.files.is_some(),
            ContentFormat::Other(_) => false,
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
        self.rtf.map(str::to_owned).ok_or_else(|| "no RTF".into())
    }

    fn get_html(&self) -> clipboard_rs::Result<String> {
        self.html.map(str::to_owned).ok_or_else(|| "no HTML".into())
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
        self.files
            .map(|files| files.iter().map(|&file| file.to_owned()).collect())
            .ok_or_else(|| "no files".into())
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
    let contents = read_contents(
        &FakePasteboard {
            text: Some(""),
            image: Some(FakeImage::Pixels(3, 2)),
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert!(
        matches!(&contents[..], [ClipContent::Image(_)]),
        "{contents:?}"
    );
}

#[test]
fn an_empty_image_is_not_read() {
    let contents = read_contents(
        &FakePasteboard {
            image: Some(FakeImage::Empty),
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert!(contents.is_empty(), "{contents:?}");
}

#[test]
fn an_empty_pasteboard_has_no_contents() {
    assert!(read_contents(&FakePasteboard::default(), MAX_CHANGE_BYTES).is_empty());
}

/// What is read first goes last when a copy is too large.
#[test]
fn formats_are_read_text_files_html_rtf_image() {
    let contents = read_contents(
        &FakePasteboard {
            text: Some("x"),
            html: Some("<b>x</b>"),
            rtf: Some("{}"),
            files: Some(&["/a"]),
            image: Some(FakeImage::Pixels(3, 2)),
        },
        MAX_CHANGE_BYTES,
    );

    let order: Vec<ClipFormat> = contents.iter().map(ClipContent::format).collect();
    assert_eq!(
        order,
        [
            ClipFormat::Text,
            ClipFormat::Files,
            ClipFormat::Html,
            ClipFormat::Rtf,
            ClipFormat::Image,
        ]
    );
}

#[test]
fn a_format_that_does_not_fit_is_left_out_and_a_later_smaller_one_is_kept() {
    let contents = read_contents(
        &FakePasteboard {
            text: Some("hello"),
            html: Some("<b>hello</b>"),
            rtf: Some("rtf!"),
            ..FakePasteboard::default()
        },
        10,
    );

    assert_eq!(
        contents,
        [
            ClipContent::Text("hello".to_owned()),
            ClipContent::Rtf("rtf!".to_owned()),
        ]
    );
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
        ClipboardContent::Files(paths) if paths == ["/a b", "/c"]
    ));
}

/// An encoder would refuse these bytes, so they arrive only when none
/// runs.
#[test]
fn an_image_is_written_byte_for_byte() {
    let bytes = b"\x89PNG\r\n\x1a\nas copied".to_vec();
    assert!(matches!(
        pasteboard_content(ClipContent::Image(bytes.clone())),
        ClipboardContent::Other(format, written) if format == "public.png" && written == bytes
    ));
}

/// Marks alone would clear the pasteboard and report a paste.
#[test]
fn a_write_without_content_is_nothing_to_write_whatever_its_marks() {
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
