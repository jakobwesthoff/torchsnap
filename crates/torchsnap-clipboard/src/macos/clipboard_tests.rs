// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The write conversion needs no pasteboard, so these tests leave what
// the user copied alone.

use super::*;
use crate::ClipFormat;
use crate::marks::OWN_WRITE_TYPE;
use objc2_foundation::NSData;

/// A pasteboard that offers what it is given.
#[derive(Default)]
struct FakePasteboard {
    text: Option<&'static str>,
    html: Option<&'static str>,
    rtf: Option<&'static str>,
    files: Option<&'static [&'static str]>,
    /// The bytes of each picture type.
    pictures: &'static [(&'static str, &'static [u8])],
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
        self.pictures
            .iter()
            .find(|(name, _)| *name == format)
            .map(|(_, bytes)| bytes.to_vec())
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

    fn set_files(&self, _files: Vec<String>) -> clipboard_rs::Result<()> {
        unsupported()
    }

    fn set(&self, _contents: Vec<ClipboardContent>) -> clipboard_rs::Result<()> {
        unsupported()
    }
}

/// Reads a copy whose own picture types are `own`.
fn read_own(pasteboard: &FakePasteboard, own: &[&str], max_bytes: usize) -> Vec<ClipContent> {
    let own: Vec<String> = own.iter().map(|&name| name.to_owned()).collect();
    read_contents(pasteboard, &own, max_bytes)
}

/// Reads a copy whose picture types are all the app's own.
fn read(pasteboard: &FakePasteboard, max_bytes: usize) -> Vec<ClipContent> {
    let own: Vec<&str> = pasteboard.pictures.iter().map(|(name, _)| *name).collect();
    read_own(pasteboard, &own, max_bytes)
}

fn picture(format: crate::ImageFormat, bytes: &[u8]) -> ClipContent {
    ClipContent::Image {
        format,
        bytes: bytes.to_vec(),
    }
}

fn png_content(bytes: &[u8]) -> ClipContent {
    picture(crate::ImageFormat::Png, bytes)
}

#[test]
fn empty_text_is_skipped_and_the_image_is_read() {
    let contents = read(
        &FakePasteboard {
            text: Some(""),
            pictures: &[("public.png", b"png")],
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert_eq!(contents, [png_content(b"png")]);
}

#[test]
fn an_empty_image_is_not_read() {
    let contents = read(
        &FakePasteboard {
            pictures: &[("public.png", b"")],
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert!(contents.is_empty(), "{contents:?}");
}

#[test]
fn an_empty_pasteboard_has_no_contents() {
    assert!(read(&FakePasteboard::default(), MAX_CHANGE_BYTES).is_empty());
}

/// What is read first goes last when a copy is too large.
#[test]
fn formats_are_read_text_files_html_rtf_image() {
    let contents = read(
        &FakePasteboard {
            text: Some("x"),
            html: Some("<b>x</b>"),
            rtf: Some("{}"),
            files: Some(&["/a"]),
            pictures: &[("public.png", b"png")],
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
    let contents = read(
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

/// The TIFF stands for the one macOS adds, which the app's own types lack.
#[test]
fn a_picture_is_read_byte_for_byte_in_the_type_of_its_app() {
    let pasteboard = FakePasteboard {
        pictures: &[("public.tiff", b"added"), ("public.jpeg", b"as copied")],
        ..FakePasteboard::default()
    };

    let contents = read_own(&pasteboard, &["public.jpeg"], MAX_CHANGE_BYTES);

    assert_eq!(contents, [picture(crate::ImageFormat::Jpeg, b"as copied")]);
}

#[test]
fn a_copy_without_a_picture_type_of_its_own_has_no_picture() {
    let pasteboard = FakePasteboard {
        pictures: &[("public.tiff", b"added")],
        ..FakePasteboard::default()
    };

    let contents = read_own(&pasteboard, &[], MAX_CHANGE_BYTES);

    assert!(contents.is_empty(), "{contents:?}");
}

#[test]
fn the_icon_of_a_copied_file_is_not_read() {
    let contents = read(
        &FakePasteboard {
            files: Some(&["/a"]),
            pictures: &[("com.apple.icns", b"icon")],
            ..FakePasteboard::default()
        },
        MAX_CHANGE_BYTES,
    );

    assert_eq!(contents, [ClipContent::Files(vec![PathBuf::from("/a")])]);
}

#[test]
fn a_picture_is_kept_up_to_the_bound_and_left_out_past_it() {
    let pasteboard = FakePasteboard {
        pictures: &[("public.png", b"picture")],
        ..FakePasteboard::default()
    };

    let fits = read(&pasteboard, 7);
    let past = read(&pasteboard, 6);

    assert_eq!(fits, [png_content(b"picture")]);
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
        pasteboard_content(png_content(&bytes)),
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
            matches!(written_type(&format), Ok(found) if found == name),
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

/// On a pasteboard of its own, so that the user's copy stays alone.
#[test]
fn a_written_jpeg_is_the_one_picture_type_of_its_program() {
    let pasteboard = NSPasteboard::pasteboardWithUniqueName();
    pasteboard.clearContents();
    let written = pasteboard.setData_forType(
        Some(&NSData::with_bytes(b"a jpeg")),
        &NSString::from_str("public.jpeg"),
    );

    let own = own_picture_types(&pasteboard);
    // SAFETY: `releaseGlobally` takes no argument and returns nothing, and the
    // pasteboard is not used after it.
    let () = unsafe { objc2::msg_send![&*pasteboard, releaseGlobally] };

    assert!(written);
    assert_eq!(own, ["public.jpeg"]);
}
