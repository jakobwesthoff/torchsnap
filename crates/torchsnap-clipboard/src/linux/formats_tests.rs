// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

// Offered type lists as measured (vm-logs/xfce/watch-x11.log and
// vm-logs/kde/watch-dc_--proto_ext.log).

const MOUSEPAD: &[&str] = &[
    "TIMESTAMP",
    "TARGETS",
    "MULTIPLE",
    "SAVE_TARGETS",
    "GTK_TEXT_BUFFER_CONTENTS",
    "application/x-gtk-text-buffer-rich-text",
    "UTF8_STRING",
    "COMPOUND_TEXT",
    "TEXT",
    "STRING",
    "text/plain;charset=utf-8",
    "text/plain",
];

const FIREFOX_TEXT: &[&str] = &[
    "TIMESTAMP",
    "TARGETS",
    "MULTIPLE",
    "SAVE_TARGETS",
    "text/html",
    "text/_moz_htmlcontext",
    "text/_moz_htmlinfo",
    "UTF8_STRING",
    "COMPOUND_TEXT",
    "TEXT",
    "STRING",
    "text/plain;charset=utf-8",
    "text/plain",
    "text/x-moz-url-priv",
];

const FIREFOX_IMAGE: &[&str] = &[
    "text/html",
    "text/_moz_htmlinfo",
    "text/_moz_htmlcontext",
    "image/png",
    "image/avif",
    "image/bmp",
    "image/jpeg",
    "image/tiff",
    "image/webp",
];

const THUNAR: &[&str] = &[
    "TIMESTAMP",
    "TARGETS",
    "MULTIPLE",
    "text/uri-list",
    "x-special/gnome-copied-files",
    "UTF8_STRING",
];

const DOLPHIN: &[&str] = &[
    "text/uri-list",
    "application/x-kde4-urilist",
    "application/vnd.portal.filetransfer",
    "application/x-kde-source-id",
];

const KEEPASSXC: &[&str] = &[
    "text/plain",
    "x-kde-passwordManagerHint",
    "text/plain;charset=utf-8",
];

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn mousepad_reads_text_in_row_order() {
    assert_eq!(
        read_plan(MOUSEPAD),
        [(
            ClipFormat::Text,
            vec!["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
        )]
    );
}

#[test]
fn firefox_text_reads_text_and_html() {
    assert_eq!(
        read_plan(FIREFOX_TEXT),
        [
            (
                ClipFormat::Text,
                vec!["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
            ),
            (ClipFormat::Html, vec!["text/html"]),
        ]
    );
}

#[test]
fn firefox_image_reads_html_and_png_only() {
    assert_eq!(
        read_plan(FIREFOX_IMAGE),
        [
            (ClipFormat::Html, vec!["text/html"]),
            (ClipFormat::Image, vec!["image/png"]),
        ]
    );
}

#[test]
fn file_managers_read_files_with_uri_list_first() {
    assert_eq!(
        read_plan(THUNAR),
        [
            (ClipFormat::Text, vec!["UTF8_STRING"]),
            (
                ClipFormat::Files,
                vec!["text/uri-list", "x-special/gnome-copied-files"]
            ),
        ]
    );
    assert_eq!(
        read_plan(DOLPHIN),
        [(ClipFormat::Files, vec!["text/uri-list"])]
    );
}

#[test]
fn the_hint_is_no_content_type() {
    assert_eq!(
        read_plan(KEEPASSXC),
        [(
            ClipFormat::Text,
            vec!["text/plain;charset=utf-8", "text/plain"]
        )]
    );
}

#[test]
fn rtf_reads_both_of_its_types() {
    assert_eq!(
        read_plan(&["text/richtext", "text/rtf"]),
        [(ClipFormat::Rtf, vec!["text/rtf", "text/richtext"])]
    );
}

#[test]
fn utf8_text_is_read_as_it_is_also_without_a_charset() {
    assert_eq!(
        content_of(ClipFormat::Text, "text/plain", "größe".as_bytes().to_vec())
            .expect("UTF-8 text"),
        ClipContent::Text("größe".to_owned())
    );
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    assert!(matches!(
        content_of(ClipFormat::Text, "text/plain", b"gr\xf6\xdfe".to_vec()),
        Err(ReadFailure::Refused)
    ));
}

/// Firefox's HTML starts with this ASCII prefix on both routes
/// (vm-logs/xfce/watch-x11.log:81).
#[test]
fn firefox_html_keeps_its_meta_prefix() {
    let html = "<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\"><b>x</b>";
    assert_eq!(
        content_of(ClipFormat::Html, "text/html", html.as_bytes().to_vec()).expect("UTF-8 HTML"),
        ClipContent::Html(html.to_owned())
    );
}

#[test]
fn an_empty_answer_is_missing() {
    assert!(matches!(
        content_of(ClipFormat::Text, "UTF8_STRING", Vec::new()),
        Err(ReadFailure::Refused)
    ));
    assert!(matches!(
        content_of(ClipFormat::Image, "image/png", Vec::new()),
        Err(ReadFailure::Refused)
    ));
}

#[test]
fn a_picture_is_taken_as_its_type_says_whatever_its_bytes() {
    for (mime, format) in [
        ("image/png", ImageFormat::Png),
        ("image/webp", ImageFormat::Webp),
        ("image/jpeg", ImageFormat::Jpeg),
        ("image/gif", ImageFormat::Gif),
        ("image/tiff", ImageFormat::Tiff),
        ("image/bmp", ImageFormat::Bmp),
        ("image/x-bmp", ImageFormat::Other("image/x-bmp".to_owned())),
    ] {
        assert_eq!(
            content_of(ClipFormat::Image, mime, b"bytes".to_vec()).expect("a picture"),
            ClipContent::Image {
                format,
                bytes: b"bytes".to_vec(),
            },
            "{mime}"
        );
    }
}

/// The type read for a picture, `None` when none of `offered` is one.
fn picture_read<'a>(offered: &[&'a str]) -> Option<&'a str> {
    read_plan(offered)
        .into_iter()
        .find(|(format, _)| *format == ClipFormat::Image)
        .map(|(_, types)| {
            assert_eq!(types.len(), 1, "{types:?}");
            types[0]
        })
}

#[test]
fn a_picture_is_read_in_the_first_of_the_six_types_offered() {
    let mut offered = vec![
        "image/avif",
        "image/bmp",
        "image/tiff",
        "image/gif",
        "image/jpeg",
        "image/webp",
        "image/png",
    ];
    for expected in [
        "image/png",
        "image/webp",
        "image/jpeg",
        "image/gif",
        "image/tiff",
        "image/bmp",
        "image/avif",
    ] {
        assert_eq!(picture_read(&offered), Some(expected), "{offered:?}");
        offered.retain(|&mime| mime != expected);
    }
}

#[test]
fn without_one_of_the_six_the_first_other_picture_type_is_read() {
    let long = format!("image/{}", "a".repeat(250));
    let offered = [
        "text/plain",
        "image/with space",
        "image/br\neak",
        &long,
        "image/x-first",
        "image/heic",
    ];

    assert_eq!(picture_read(&offered), Some("image/x-first"));
    assert_eq!(picture_read(&offered[..4]), None);
}

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

#[test]
fn file_lists_are_read_as_paths() {
    assert_eq!(
        content_of(
            ClipFormat::Files,
            "text/uri-list",
            b"file:///a%20b\r\nfile:///c\r\n".to_vec()
        )
        .expect("two files"),
        ClipContent::Files(paths(&["/a b", "/c"]))
    );
    assert_eq!(
        content_of(
            ClipFormat::Files,
            "x-special/gnome-copied-files",
            b"copy\nfile:///a".to_vec()
        )
        .expect("one file"),
        ClipContent::Files(paths(&["/a"]))
    );
}

/// A file name that is not UTF-8 is rare on a desktop but valid on
/// Linux; the change keeps it.
#[test]
fn a_file_whose_path_is_not_utf8_is_kept() {
    assert_eq!(
        content_of(
            ClipFormat::Files,
            "text/uri-list",
            b"file:///bad%FF\r\n".to_vec()
        )
        .expect("one file"),
        ClipContent::Files(vec![PathBuf::from(OsString::from_vec(
            b"/bad\xff".to_vec()
        ))])
    );
}

#[test]
fn a_file_list_without_a_local_file_is_refused() {
    assert!(matches!(
        content_of(
            ClipFormat::Files,
            "text/uri-list",
            b"https://example.org/\r\n".to_vec()
        ),
        Err(ReadFailure::Refused)
    ));
}

fn unmarked(route: Route, contents: Vec<ClipContent>) -> Vec<(String, Vec<u8>)> {
    write_items(route, contents, &WriteMarks::default()).expect("every content has a type")
}

fn offered_types(items: &[(String, Vec<u8>)]) -> Vec<&str> {
    items.iter().map(|(mime, _)| mime.as_str()).collect()
}

fn text(value: &str) -> ClipContent {
    ClipContent::Text(value.to_owned())
}

#[test]
fn text_is_written_under_its_utf8_types_and_never_as_string() {
    let items = unmarked(Route::DataControl, vec![text("hello")]);
    assert_eq!(
        offered_types(&items),
        ["text/plain;charset=utf-8", "text/plain"]
    );
    assert!(items.iter().all(|(_, bytes)| bytes == b"hello"));
}

#[test]
fn html_rtf_and_png_are_written_under_one_type_each() {
    let items = unmarked(
        Route::DataControl,
        vec![
            ClipContent::Html("<b>x</b>".to_owned()),
            ClipContent::Rtf("{\\rtf1 x}".to_owned()),
            ClipContent::Image {
                format: ImageFormat::Png,
                bytes: PNG_SIGNATURE.to_vec(),
            },
        ],
    );
    assert_eq!(
        items,
        [
            ("text/html".to_owned(), b"<b>x</b>".to_vec()),
            ("text/rtf".to_owned(), b"{\\rtf1 x}".to_vec()),
            ("image/png".to_owned(), PNG_SIGNATURE.to_vec()),
        ]
    );
}

fn picture(format: ImageFormat) -> ClipContent {
    ClipContent::Image {
        format,
        bytes: b"pic".to_vec(),
    }
}

#[test]
fn a_picture_is_written_under_the_type_of_its_format() {
    for (format, mime) in [
        (ImageFormat::Png, "image/png"),
        (ImageFormat::Jpeg, "image/jpeg"),
        (ImageFormat::Webp, "image/webp"),
        (ImageFormat::Gif, "image/gif"),
        (ImageFormat::Tiff, "image/tiff"),
        (ImageFormat::Bmp, "image/bmp"),
        (ImageFormat::Other("image/heic".to_owned()), "image/heic"),
    ] {
        assert_eq!(
            unmarked(Route::X11, vec![picture(format)]),
            [(mime.to_owned(), b"pic".to_vec())]
        );
    }
}

/// A gadget could otherwise offer any type, the marks included.
#[test]
fn another_name_that_is_no_picture_type_is_refused() {
    let long = format!("image/{}", "a".repeat(250));
    for name in [
        "text/plain",
        OWN_WRITE_TYPE,
        "image/a b",
        "image/\u{e4}",
        &long,
    ] {
        let other = picture(ImageFormat::Other(name.to_owned()));
        let written = write_items(Route::X11, vec![other], &WriteMarks::default());
        assert!(
            matches!(&written, Err(ClipboardError::NoPictureType(refused)) if refused == name),
            "{name}: {written:?}"
        );
    }
}

#[test]
fn files_are_written_as_uri_lists_and_gnome_copied_files() {
    let items = unmarked(
        Route::DataControl,
        vec![ClipContent::Files(paths(&["/a b", "/c"]))],
    );
    assert_eq!(
        items,
        [
            (
                "text/uri-list".to_owned(),
                b"file:///a%20b\r\nfile:///c\r\n".to_vec()
            ),
            (
                "application/x-kde4-urilist".to_owned(),
                b"file:///a%20b\r\nfile:///c\r\n".to_vec()
            ),
            (
                "x-special/gnome-copied-files".to_owned(),
                b"copy\nfile:///a%20b\nfile:///c".to_vec()
            ),
        ]
    );
}

#[test]
fn x11_also_writes_text_as_utf8_string_and_never_as_string() {
    let items = unmarked(Route::X11, vec![text("hello")]);
    assert_eq!(
        offered_types(&items),
        ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
    );
    assert!(items.iter().all(|(_, bytes)| bytes == b"hello"));
}

#[test]
fn utf8_string_is_written_on_x11_only() {
    let contents = || {
        vec![
            ClipContent::Html("<b>x</b>".to_owned()),
            ClipContent::Files(paths(&["/a"])),
        ]
    };
    assert_eq!(
        unmarked(Route::X11, contents()),
        unmarked(Route::DataControl, contents())
    );
}

/// The pair KeePassXC writes, which the watch reads as concealed.
#[test]
fn a_concealed_write_offers_the_password_hint_secret() {
    let concealed = WriteMarks {
        concealed: true,
        ..WriteMarks::default()
    };
    let items = write_items(Route::DataControl, vec![text("x")], &concealed)
        .expect("every content has a type");
    assert!(items.contains(&("x-kde-passwordManagerHint".to_owned(), b"secret".to_vec())));
}

/// What is read first goes last when a copy is too large.
#[test]
fn formats_are_read_text_files_html_rtf_image() {
    let order: Vec<ClipFormat> = read_plan(&[
        "image/png",
        "text/rtf",
        "text/html",
        "text/uri-list",
        "text/plain",
    ])
    .into_iter()
    .map(|(format, _)| format)
    .collect();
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
