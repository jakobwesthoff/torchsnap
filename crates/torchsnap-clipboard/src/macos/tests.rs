// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The write conversion needs no pasteboard, so these tests leave what
// the user copied alone.

use super::*;
use crate::ClipFormat;
use crate::marks::OWN_WRITE_TYPE;
use clipboard_rs::RustImageData;
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;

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
    /// What `public.png` holds. clipboard-rs reads the image from these
    /// bytes when the type is there, and from `image` only when it is not.
    png_type: Option<Vec<u8>>,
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
            ContentFormat::Image => self.image.is_some() || self.png_type.is_some(),
            ContentFormat::Html => self.html.is_some(),
            ContentFormat::Rtf => self.rtf.is_some(),
            ContentFormat::Files => self.files.is_some(),
            ContentFormat::Other(_) => false,
        }
    }

    fn clear(&self) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn get_buffer(&self, format: &str) -> clipboard_rs::Result<Vec<u8>> {
        self.png_type
            .clone()
            .filter(|_| format == "public.png")
            .ok_or_else(|| "no data".into())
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
        if let Some(bytes) = &self.png_type {
            return RustImageData::from_bytes(bytes);
        }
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
        matches!(&contents[..], [ClipContent::Image { .. }]),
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
            png_type: None,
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

fn encoded(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, format)
        .expect("memory takes the image");
    bytes.into_inner()
}

fn pasteboard_with_png_type(bytes: Vec<u8>) -> FakePasteboard {
    FakePasteboard {
        png_type: Some(bytes),
        ..FakePasteboard::default()
    }
}

/// The dimensions of the one content, which has to be a PNG.
fn only_png_dimensions(contents: &[ClipContent]) -> (u32, u32) {
    let [
        ClipContent::Image {
            format: crate::ImageFormat::Png,
            bytes: png,
        },
    ] = contents
    else {
        panic!("not one image: {contents:?}");
    };
    let image = image::load_from_memory_with_format(png, ImageFormat::Png).expect("a PNG");
    (image.width(), image.height())
}

fn png_content(bytes: Vec<u8>) -> ClipContent {
    ClipContent::Image {
        format: crate::ImageFormat::Png,
        bytes,
    }
}

/// Encoding the pixels again would make 8-bit RGBA of both.
#[test]
fn a_copied_png_is_read_byte_for_byte() {
    for image in [DynamicImage::new_luma8(3, 2), DynamicImage::new_rgb16(3, 2)] {
        let png = encoded(&image, ImageFormat::Png);

        let contents = read_contents(&pasteboard_with_png_type(png.clone()), MAX_CHANGE_BYTES);

        assert_eq!(contents, [png_content(png)], "{:?}", image.color());
    }
}

#[test]
fn another_picture_under_the_png_type_is_converted_to_png() {
    let jpeg = encoded(&DynamicImage::new_rgb8(3, 2), ImageFormat::Jpeg);

    let contents = read_contents(&pasteboard_with_png_type(jpeg), MAX_CHANGE_BYTES);

    assert_eq!(only_png_dimensions(&contents), (3, 2));
}

#[test]
fn bytes_under_the_png_type_that_are_no_picture_are_not_read() {
    for bytes in [b"".to_vec(), b"no picture".to_vec()] {
        let contents = read_contents(&pasteboard_with_png_type(bytes), MAX_CHANGE_BYTES);

        assert!(contents.is_empty(), "{contents:?}");
    }
}

#[test]
fn an_image_without_the_png_type_is_converted_to_png() {
    let contents = read_contents(
        &FakePasteboard {
            image: Some(FakeImage::Pixels(3, 2)),
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert_eq!(only_png_dimensions(&contents), (3, 2));
}

#[test]
fn a_copied_png_is_kept_up_to_the_bound_and_left_out_past_it() {
    let png = encoded(&DynamicImage::new_luma8(3, 2), ImageFormat::Png);
    let pasteboard = pasteboard_with_png_type(png.clone());

    let fits = read_contents(&pasteboard, png.len());
    let past = read_contents(&pasteboard, png.len() - 1);

    assert_eq!(fits, [png_content(png)]);
    assert!(past.is_empty(), "{past:?}");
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
        Ok(ClipboardContent::Files(paths)) if paths == ["/a b", "/c"]
    ));
}

/// An encoder would refuse these bytes, so they arrive only when none
/// runs.
#[test]
fn an_image_is_written_byte_for_byte() {
    let bytes = b"\x89PNG\r\n\x1a\nas copied".to_vec();
    assert!(matches!(
        pasteboard_content(png_content(bytes.clone())),
        Ok(ClipboardContent::Other(format, written)) if format == "public.png" && written == bytes
    ));
}

/// The system knows each of these names as a picture type.
#[test]
fn a_picture_is_written_under_the_type_of_its_format() {
    for (format, name) in [
        (crate::ImageFormat::Png, "public.png"),
        (crate::ImageFormat::Jpeg, "public.jpeg"),
        (crate::ImageFormat::Webp, "org.webmproject.webp"),
        (crate::ImageFormat::Gif, "com.compuserve.gif"),
        (crate::ImageFormat::Tiff, "public.tiff"),
        (crate::ImageFormat::Bmp, "com.microsoft.bmp"),
    ] {
        assert!(
            matches!(picture_type_of(&format), Ok(found) if found == name),
            "{name}"
        );
        assert!(is_picture_type(name), "{name}");
    }
}

#[test]
fn another_picture_type_is_written_under_its_name() {
    let heic = ClipContent::Image {
        format: crate::ImageFormat::Other("public.heic".to_owned()),
        bytes: b"heic".to_vec(),
    };
    assert!(matches!(
        pasteboard_content(heic),
        Ok(ClipboardContent::Other(format, _)) if format == "public.heic"
    ));
}

/// A gadget could otherwise write any type, the marks included.
#[test]
fn another_name_that_is_no_picture_type_is_refused() {
    for name in [
        "public.plain-text",
        "public.file-url",
        OWN_WRITE_TYPE,
        "not a type",
    ] {
        let other = ClipContent::Image {
            format: crate::ImageFormat::Other(name.to_owned()),
            bytes: b"x".to_vec(),
        };
        assert!(
            matches!(
                pasteboard_content(other),
                Err(ClipboardError::NoPictureType(refused)) if refused == name
            ),
            "{name}"
        );
    }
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
