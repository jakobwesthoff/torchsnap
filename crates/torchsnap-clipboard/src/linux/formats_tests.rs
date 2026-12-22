// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::marks::OWN_WRITE_TYPE;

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
fn utf8_text_is_stored_as_it_is_also_without_a_charset() {
    assert_eq!(
        stored_bytes(ClipFormat::Text, "text/plain", "größe".as_bytes().to_vec())
            .expect("UTF-8 text"),
        "größe".as_bytes()
    );
}

#[test]
fn text_that_is_not_utf8_is_refused() {
    assert!(matches!(
        stored_bytes(ClipFormat::Text, "text/plain", b"gr\xf6\xdfe".to_vec()),
        Err(ReadFailure::Refused)
    ));
}

/// Firefox's HTML starts with this ASCII prefix on both routes
/// (vm-logs/xfce/watch-x11.log:81).
#[test]
fn firefox_html_keeps_its_meta_prefix() {
    let html = b"<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\"><b>x</b>";
    assert_eq!(
        stored_bytes(ClipFormat::Html, "text/html", html.to_vec()).expect("UTF-8 HTML"),
        html
    );
}

#[test]
fn an_empty_answer_is_missing() {
    assert!(matches!(
        stored_bytes(ClipFormat::Text, "UTF8_STRING", Vec::new()),
        Err(ReadFailure::Refused)
    ));
}

#[test]
fn png_needs_its_signature() {
    let png = [PNG_SIGNATURE, b"rest"].concat();
    assert_eq!(
        stored_bytes(ClipFormat::Image, "image/png", png.clone()).expect("a PNG"),
        png
    );
    assert!(matches!(
        stored_bytes(ClipFormat::Image, "image/png", b"GIF89a".to_vec()),
        Err(ReadFailure::Refused)
    ));
}

#[test]
fn file_lists_are_stored_as_json() {
    assert_eq!(
        stored_bytes(
            ClipFormat::Files,
            "text/uri-list",
            b"file:///a%20b\r\nfile:///c\r\n".to_vec()
        )
        .expect("two files"),
        br#"["/a b","/c"]"#
    );
    assert_eq!(
        stored_bytes(
            ClipFormat::Files,
            "x-special/gnome-copied-files",
            b"copy\nfile:///a".to_vec()
        )
        .expect("one file"),
        br#"["/a"]"#
    );
}

#[test]
fn a_file_list_without_a_local_file_is_refused() {
    assert!(matches!(
        stored_bytes(
            ClipFormat::Files,
            "text/uri-list",
            b"https://example.org/\r\n".to_vec()
        ),
        Err(ReadFailure::Refused)
    ));
}

fn offered_types(items: &[(String, Vec<u8>)]) -> Vec<&str> {
    items.iter().map(|(mime, _)| mime.as_str()).collect()
}

#[test]
fn text_is_written_under_its_utf8_types_and_never_as_string() {
    let items = write_items(
        Route::DataControl,
        vec![(ClipFormat::Text, b"hello".to_vec())],
    );
    assert_eq!(
        offered_types(&items),
        ["text/plain;charset=utf-8", "text/plain"]
    );
    assert!(items.iter().all(|(_, bytes)| bytes == b"hello"));
}

#[test]
fn html_rtf_and_png_are_written_under_one_type_each() {
    let items = write_items(
        Route::DataControl,
        vec![
            (ClipFormat::Html, b"<b>x</b>".to_vec()),
            (ClipFormat::Rtf, b"{\\rtf1 x}".to_vec()),
            (ClipFormat::Image, PNG_SIGNATURE.to_vec()),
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

#[test]
fn files_are_written_as_uri_lists_and_gnome_copied_files() {
    let items = write_items(
        Route::DataControl,
        vec![(ClipFormat::Files, br#"["/a b","/c"]"#.to_vec())],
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
fn the_write_items_never_hold_the_marker() {
    let items = write_items(
        Route::DataControl,
        vec![
            (ClipFormat::Text, b"x".to_vec()),
            (ClipFormat::Files, br#"["/a"]"#.to_vec()),
        ],
    );
    assert!(!offered_types(&items).contains(&OWN_WRITE_TYPE));
}

#[test]
fn x11_also_writes_text_as_utf8_string_and_never_as_string() {
    let items = write_items(Route::X11, vec![(ClipFormat::Text, b"hello".to_vec())]);
    assert_eq!(
        offered_types(&items),
        ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
    );
    assert!(items.iter().all(|(_, bytes)| bytes == b"hello"));
}

#[test]
fn utf8_string_is_written_on_x11_only() {
    let formats = || {
        vec![
            (ClipFormat::Html, b"<b>x</b>".to_vec()),
            (ClipFormat::Files, br#"["/a"]"#.to_vec()),
        ]
    };
    assert_eq!(
        write_items(Route::X11, formats()),
        write_items(Route::DataControl, formats())
    );
}
