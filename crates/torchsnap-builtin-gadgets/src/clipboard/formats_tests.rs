// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use clipboard_rs::{ClipboardContent, RustImageData};
use image::DynamicImage;

use super::*;

/// What the fake pasteboard holds in place of an image.
#[derive(Clone, Copy)]
enum FakeImage {
    Pixels(u32, u32),
    Empty,
}

/// A pasteboard whose text and files can change between reads, so a
/// test can model a copy that lands while a capture is running.
/// Each queue yields its values in order and then keeps repeating
/// the last one.
#[derive(Default)]
struct FakeClipboard {
    texts: RefCell<VecDeque<String>>,
    files: RefCell<VecDeque<Vec<String>>>,
    image: Option<FakeImage>,
    image_reads: Cell<usize>,
}

impl FakeClipboard {
    fn with_texts(mut self, texts: &[&str]) -> Self {
        self.texts = RefCell::new(texts.iter().map(|t| t.to_string()).collect());
        self
    }

    fn with_files(mut self, reads: &[&[&str]]) -> Self {
        self.files = RefCell::new(
            reads
                .iter()
                .map(|paths| paths.iter().map(|p| p.to_string()).collect())
                .collect(),
        );
        self
    }

    fn with_image(mut self, image: FakeImage) -> Self {
        self.image = Some(image);
        self
    }
}

fn next_value<T: Clone>(queue: &RefCell<VecDeque<T>>) -> Option<T> {
    let mut queue = queue.borrow_mut();
    if queue.len() > 1 {
        queue.pop_front()
    } else {
        queue.front().cloned()
    }
}

fn unsupported<T>() -> clipboard_rs::Result<T> {
    Err("not supported by the fake clipboard".into())
}

impl Clipboard for FakeClipboard {
    fn available_formats(&self) -> clipboard_rs::Result<Vec<String>> {
        unsupported()
    }

    fn has(&self, format: ContentFormat) -> bool {
        match format {
            ContentFormat::Text => !self.texts.borrow().is_empty(),
            ContentFormat::Files => !self.files.borrow().is_empty(),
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
        next_value(&self.texts).ok_or_else(|| "no text".into())
    }

    fn get_rich_text(&self) -> clipboard_rs::Result<String> {
        unsupported()
    }

    fn get_html(&self) -> clipboard_rs::Result<String> {
        unsupported()
    }

    fn get_image(&self) -> clipboard_rs::Result<RustImageData> {
        self.image_reads.set(self.image_reads.get() + 1);
        match self.image {
            Some(FakeImage::Pixels(width, height)) => Ok(RustImageData::from_dynamic_image(
                DynamicImage::new_rgba8(width, height),
            )),
            Some(FakeImage::Empty) => Ok(RustImageData::empty()),
            None => Err("no image".into()),
        }
    }

    fn get_files(&self) -> clipboard_rs::Result<Vec<String>> {
        next_value(&self.files).ok_or_else(|| "no files".into())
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

fn formats(result: &Capture) -> Vec<ClipFormat> {
    result.contents.iter().map(ClipContent::format).collect()
}

// -----------------------------------------------------
// Display text and stored content describe one copy
// -----------------------------------------------------

#[test]
fn display_text_describes_the_captured_text_when_the_clipboard_changes_after_capture() {
    let clipboard = FakeClipboard::default().with_texts(&["first copy", "second copy"]);

    let result = extract_all_formats(&clipboard);

    assert_eq!(
        result.contents,
        [ClipContent::Text("first copy".to_owned())]
    );
    assert_eq!(result.display_text, "first copy");
}

#[test]
fn display_text_describes_the_captured_files_when_the_clipboard_changes_after_capture() {
    let clipboard =
        FakeClipboard::default().with_files(&[&["/first/report.pdf"], &["/second/photo.jpg"]]);

    let result = extract_all_formats(&clipboard);

    assert_eq!(result.display_text, "report.pdf");
}

#[test]
fn an_image_is_read_from_the_clipboard_once_per_capture() {
    let clipboard = FakeClipboard::default().with_image(FakeImage::Pixels(3, 2));

    extract_all_formats(&clipboard);

    assert_eq!(clipboard.image_reads.get(), 1);
}

// -----------------------------------------------------
// Display priority
// -----------------------------------------------------

#[test]
fn files_take_precedence_over_text() {
    let clipboard = FakeClipboard::default()
        .with_files(&[&["/a/report.pdf"]])
        .with_texts(&["/a/report.pdf"]);

    let result = extract_all_formats(&clipboard);

    assert_eq!(formats(&result), [ClipFormat::Text, ClipFormat::Files]);
    assert_eq!(result.display_text, "report.pdf");
}

#[test]
fn several_files_show_their_count_and_names() {
    let clipboard = FakeClipboard::default().with_files(&[&["/a/a.txt", "/b/b.txt"]]);

    let result = extract_all_formats(&clipboard);

    assert_eq!(result.display_text, "2 files: a.txt, b.txt");
}

#[test]
fn an_image_shows_its_size() {
    let clipboard = FakeClipboard::default().with_image(FakeImage::Pixels(3, 2));

    let result = extract_all_formats(&clipboard);

    assert_eq!(formats(&result), [ClipFormat::Image]);
    assert_eq!(result.display_text, "Image (3×2)");
}

#[test]
fn text_takes_precedence_over_an_image() {
    let clipboard = FakeClipboard::default()
        .with_texts(&["caption"])
        .with_image(FakeImage::Pixels(3, 2));

    let result = extract_all_formats(&clipboard);

    assert_eq!(result.display_text, "caption");
}

#[test]
fn an_empty_clipboard_captures_nothing() {
    let result = extract_all_formats(&FakeClipboard::default());

    assert!(result.contents.is_empty());
    assert_eq!(result.display_text, "");
}

#[test]
fn long_text_is_cut_to_the_display_maximum() {
    let long = "x".repeat(MAX_DISPLAY_TEXT_CHARS + 10);
    let clipboard = FakeClipboard::default().with_texts(&[&long]);

    let result = extract_all_formats(&clipboard);

    assert_eq!(result.display_text.chars().count(), MAX_DISPLAY_TEXT_CHARS);
    assert_eq!(result.contents, [ClipContent::Text(long)]);
}

#[test]
fn empty_text_is_skipped_and_the_image_is_shown() {
    let clipboard = FakeClipboard::default()
        .with_texts(&[""])
        .with_image(FakeImage::Pixels(3, 2));

    let result = extract_all_formats(&clipboard);

    assert_eq!(formats(&result), [ClipFormat::Image]);
    assert_eq!(result.display_text, "Image (3×2)");
}

#[test]
fn an_empty_image_is_not_captured() {
    let clipboard = FakeClipboard::default().with_image(FakeImage::Empty);

    let result = extract_all_formats(&clipboard);

    assert!(result.contents.is_empty());
    assert_eq!(result.display_text, "");
}

#[test]
fn an_image_without_a_readable_header_shows_no_size() {
    let capture = Capture::new(vec![ClipContent::Image(b"not a picture".to_vec())], None);

    assert_eq!(capture.display_text, "Image");
}

#[test]
fn the_primary_format_is_files_then_image_then_markup_then_text() {
    let text = || ClipContent::Text("text".to_owned());
    let html = || ClipContent::Html("<b>text</b>".to_owned());
    let rtf = || ClipContent::Rtf("{\\rtf1 text}".to_owned());
    let files = || ClipContent::Files(vec!["/tmp/a.png".into()]);
    let image = || ClipContent::Image(b"png".to_vec());

    for (contents, expected) in [
        (vec![text()], ClipFormat::Text),
        (vec![text(), rtf()], ClipFormat::Rtf),
        (vec![text(), html(), rtf()], ClipFormat::Html),
        (vec![text(), html(), image()], ClipFormat::Image),
        (vec![text(), files(), image()], ClipFormat::Files),
    ] {
        assert_eq!(Capture::new(contents, None).primary_format(), expected);
    }
}
