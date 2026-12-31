// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn text(text: &str) -> Excerpt {
    Excerpt {
        text: Some(text.to_owned()),
        ..Excerpt::default()
    }
}

fn files(paths: &[&str]) -> Excerpt {
    Excerpt {
        files: Some(paths.iter().map(|path| (*path).to_owned()).collect()),
        ..Excerpt::default()
    }
}

/// The start of a PNG: the signature and the IHDR chunk up to its
/// height, which is all that `png_dimensions` reads.
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png
}

fn image(width: u32, height: u32) -> Excerpt {
    Excerpt {
        image: Some(png_header(width, height)),
        ..Excerpt::default()
    }
}

fn title_of(excerpt: &Excerpt) -> String {
    describe(excerpt).title
}

// ----- files ------------------------------------------------------------

#[test]
fn files_are_shown_by_name_and_before_their_paths_as_text() {
    let excerpt = Excerpt {
        text: Some("/a/report.pdf".to_owned()),
        ..files(&["/a/report.pdf"])
    };

    let description = describe(&excerpt);

    assert_eq!(description.title, "report.pdf");
    assert_eq!(description.index_text, "report pdf a report pdf");
}

#[test]
fn several_files_show_their_count_and_names() {
    let description = describe(&files(&["/a/a.txt", "/b/b.txt"]));

    assert_eq!(description.title, "2 files: a.txt, b.txt");
    assert_eq!(
        description.index_text,
        "2 files a txt b txt a a txt b b txt"
    );
}

#[test]
fn long_file_names_are_cut_in_the_title_and_whole_in_the_index_text() {
    let path = "/a/a-file-name-that-is-longer-than-forty-characters.txt";
    let words = "a file name that is longer than forty characters txt";

    let description = describe(&files(&[path]));

    assert_eq!(
        description.title,
        "a-file-name-that-is-longer-than-forty-ch…"
    );
    assert_eq!(description.index_text, format!("{words} a {words}"));
}

// ----- images -----------------------------------------------------------

#[test]
fn an_image_shows_its_size_unless_it_has_a_text() {
    let alone = describe(&image(3, 2));
    assert_eq!(alone.title, "Image (3×2)");
    assert_eq!(alone.index_text, "Image 3 2 ");

    let captioned = Excerpt {
        text: Some("caption".to_owned()),
        ..image(3, 2)
    };
    assert_eq!(title_of(&captioned), "caption");

    // A picture copied from a web page often comes with markup.
    let with_markup = describe(&Excerpt {
        html: Some("<img src=\"a.png\">".to_owned()),
        ..image(3, 2)
    });
    assert_eq!(with_markup.title, "Image (3×2)");
    assert_eq!(with_markup.index_text, "Image 3 2 ");
}

#[test]
fn an_image_without_a_readable_header_shows_no_size() {
    let excerpt = Excerpt {
        image: Some(b"not a picture".to_vec()),
        ..Excerpt::default()
    };

    assert_eq!(title_of(&excerpt), "Image");
}

#[test]
fn the_size_of_a_png_is_read_from_its_header() {
    // A whole PNG of 3 x 2 red pixels, as an encoder writes it.
    let png = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x03\
        \x00\x00\x00\x02\x08\x02\x00\x00\x00\x12\x16\xf1\x4d\x00\x00\x00\x10\x49\x44\x41\
        \x54\x78\xda\x63\xf8\xcf\xc0\x00\x41\x0c\x70\x16\x00\x41\xd2\x05\xfb\x6f\xf1\x16\
        \xc7\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

    assert_eq!(png_dimensions(png), Some((3, 2)));
    assert_eq!(
        png_dimensions(&png_header(70_000, 40_000)),
        Some((70_000, 40_000))
    );
}

#[test]
fn bytes_that_are_no_png_header_have_no_size() {
    let header = png_header(3, 2);
    let mut other_signature = header.clone();
    other_signature[1] = b'J';
    let mut other_chunk = header.clone();
    other_chunk[12] = b'J';

    for bytes in [
        &header[..23],
        other_signature.as_slice(),
        other_chunk.as_slice(),
        png_header(0, 2).as_slice(),
        png_header(3, 0).as_slice(),
    ] {
        assert_eq!(png_dimensions(bytes), None, "{bytes:?}");
    }
}

// ----- formats ----------------------------------------------------------

#[test]
fn a_file_list_without_a_path_is_titled_by_its_format() {
    let excerpt = Excerpt {
        files: Some(Vec::new()),
        ..Excerpt::default()
    };

    assert_eq!(describe(&excerpt).title, "Files");
}

#[test]
fn the_primary_format_is_files_then_image_then_markup_then_text() {
    let base = || text("text");
    let html = || Some("<b>text</b>".to_owned());
    let rtf = || Some("{\\rtf1 text}".to_owned());
    let paths = || Some(vec!["/tmp/a.png".to_owned()]);
    let png = || Some(b"png".to_vec());

    for (excerpt, expected) in [
        (base(), ClipFormat::Text),
        (
            Excerpt {
                rtf: rtf(),
                ..base()
            },
            ClipFormat::Rtf,
        ),
        (
            Excerpt {
                html: html(),
                rtf: rtf(),
                ..base()
            },
            ClipFormat::Html,
        ),
        (
            Excerpt {
                html: html(),
                image: png(),
                ..base()
            },
            ClipFormat::Image,
        ),
        (
            Excerpt {
                files: paths(),
                image: png(),
                ..base()
            },
            ClipFormat::Files,
        ),
    ] {
        assert_eq!(excerpt.primary_format(), expected);
        assert_eq!(describe(&excerpt).primary_format, expected);
    }
}

// ----- titles of a text -------------------------------------------------

#[test]
fn a_blank_text_is_named_by_what_it_holds_in_its_number() {
    for (blank, expected) in [
        ("\n", "1 line break"),
        ("\r\n\r\n", "2 line breaks"),
        (" ", "1 space"),
        ("\t\t", "2 tabs"),
        ("\u{00A0}", "Blank text (1 character)"),
        ("\u{00A0}\u{00A0}", "Blank text (2 characters)"),
        ("\u{200B}\u{200D}", "Blank text (2 characters)"),
        ("\u{00A0} \n", "Blank text (3 characters)"),
    ] {
        assert_eq!(title_of(&text(blank)), expected, "{blank:?}");
    }
}

#[test]
fn a_text_that_shows_something_is_not_named_as_blank() {
    assert_eq!(title_of(&text("x")), "x");
    assert_eq!(title_of(&text(" x ")), "x");
}

#[test]
fn an_empty_text_is_named_by_the_primary_format() {
    assert_eq!(title_of(&text("")), "Text");
    let with_image = Excerpt {
        text: Some(String::new()),
        ..image(3, 2)
    };
    assert_eq!(title_of(&with_image), "Image");
}

#[test]
fn a_title_shows_the_text_on_one_line_from_the_first_visible_character() {
    let spaces = format!("{}hello", " ".repeat(45));
    let invisible = format!("{}hello", "\u{200B}".repeat(45));
    let controls = format!("{}hello", "\u{0001}".repeat(45));
    let joiners = format!("{}hello", "\u{200D}".repeat(45));

    for (copied, expected) in [
        ("first\nsecond", "first second"),
        ("a\tb", "a b"),
        (
            "  several   spaces\r\nand a break",
            "several spaces and a break",
        ),
        (spaces.as_str(), "hello"),
        (invisible.as_str(), "hello"),
        (controls.as_str(), "hello"),
        (joiners.as_str(), "hello"),
        (
            "a text that is longer than the forty characters a row shows",
            "a text that is longer than the forty cha…",
        ),
    ] {
        assert_eq!(title_of(&text(copied)), expected, "{copied:?}");
    }
}

// ----- markup alone -----------------------------------------------------

#[test]
fn markup_alone_is_named_by_its_format_and_indexed_by_its_text() {
    let html = describe(&Excerpt {
        html: Some("<b>bold</b>".to_owned()),
        rtf: Some("{\\rtf1 rich}".to_owned()),
        ..Excerpt::default()
    });
    assert_eq!(html.title, "HTML");
    assert_eq!(html.index_text, " bold ");

    let rtf = describe(&Excerpt {
        rtf: Some("{\\rtf1 rich}".to_owned()),
        ..Excerpt::default()
    });
    assert_eq!(rtf.title, "Rich Text");
    assert_eq!(rtf.index_text, " rich");
}

#[test]
fn a_text_beside_markup_is_what_is_indexed() {
    let description = describe(&Excerpt {
        html: Some("<b>markup</b>".to_owned()),
        ..text("plain")
    });

    assert_eq!(description.title, "plain");
    assert_eq!(description.index_text, "plain");
}

// ----- separators -------------------------------------------------------

#[test]
fn the_index_text_holds_one_space_for_each_run_of_separators() {
    let code = describe(&text("    fn main() {\n\t\tlet a = b::c;\n    }"));

    assert_eq!(code.index_text, " fn main let a b c ");
    assert_eq!(code.title, "fn main() { let a = b::c; }");
}

#[test]
fn separators_do_not_count_against_the_cut_of_the_index_text() {
    let spread = format!("early{}late", " ".repeat(MAX_INDEX_CHARS));

    assert_eq!(describe(&text(&spread)).index_text, "early late");
}

// ----- the cut ----------------------------------------------------------

#[test]
fn the_index_text_is_cut_to_its_maximum_of_characters() {
    let long = "ü".repeat(MAX_INDEX_CHARS + 10);

    for excerpt in [
        text(&long),
        files(&[&long]),
        Excerpt {
            html: Some(long.clone()),
            ..Excerpt::default()
        },
    ] {
        assert_eq!(
            describe(&excerpt).index_text.chars().count(),
            MAX_INDEX_CHARS
        );
    }
}

#[test]
fn a_long_blank_text_is_named_by_the_characters_that_are_indexed() {
    let title = title_of(&text(&" ".repeat(MAX_INDEX_CHARS + 10)));

    assert_eq!(title, "128000 spaces");
}
