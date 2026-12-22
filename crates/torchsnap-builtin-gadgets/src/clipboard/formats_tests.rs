// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text(text: &str) -> ClipContent {
    ClipContent::Text(text.to_owned())
}

fn files(paths: &[&str]) -> ClipContent {
    ClipContent::Files(paths.iter().map(PathBuf::from).collect())
}

fn image(width: u32, height: u32) -> ClipContent {
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(width, height)
        .write_to(&mut png, ImageFormat::Png)
        .expect("encodes");
    ClipContent::Image(png.into_inner())
}

fn display_text_of(contents: Vec<ClipContent>) -> String {
    Capture::new(contents, None).display_text
}

#[test]
fn files_are_shown_by_name_and_before_their_paths_as_text() {
    assert_eq!(
        display_text_of(vec![text("/a/report.pdf"), files(&["/a/report.pdf"])]),
        "report.pdf"
    );
}

#[test]
fn several_files_show_their_count_and_names() {
    assert_eq!(
        display_text_of(vec![files(&["/a/a.txt", "/b/b.txt"])]),
        "2 files: a.txt, b.txt"
    );
}

#[test]
fn an_image_shows_its_size_unless_it_has_a_text() {
    assert_eq!(display_text_of(vec![image(3, 2)]), "Image (3×2)");
    assert_eq!(
        display_text_of(vec![text("caption"), image(3, 2)]),
        "caption"
    );
}

#[test]
fn long_text_is_cut_to_the_display_maximum_and_kept_whole() {
    let long = "x".repeat(MAX_DISPLAY_TEXT_CHARS + 10);

    let capture = Capture::new(vec![text(&long)], None);

    assert_eq!(capture.display_text.chars().count(), MAX_DISPLAY_TEXT_CHARS);
    assert_eq!(capture.contents, [text(&long)]);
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
