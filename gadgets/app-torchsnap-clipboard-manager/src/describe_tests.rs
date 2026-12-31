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

fn picture(format: ImageFormat, size: Option<(u32, u32)>) -> Excerpt {
    Excerpt {
        image: Some(Picture {
            format,
            size: size.map(|(width, height)| ImageSize { width, height }),
        }),
        ..Excerpt::default()
    }
}

fn image(width: u32, height: u32) -> Excerpt {
    picture(ImageFormat::Png, Some((width, height)))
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
fn a_picture_that_cannot_be_read_is_named_by_its_format() {
    let other = |name: &str| ImageFormat::Other(name.to_owned());
    for (format, expected) in [
        (ImageFormat::Png, "Image (PNG)"),
        (ImageFormat::Jpeg, "Image (JPEG)"),
        (other("image/heic"), "Image (HEIC)"),
        (other("public.heic"), "Image (HEIC)"),
        (other("image/svg+xml"), "Image (SVG)"),
        (other("public.svg-image"), "Image (SVG)"),
        (other("odd/"), "Image"),
    ] {
        assert_eq!(
            title_of(&picture(format.clone(), None)),
            expected,
            "{format:?}"
        );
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
    let png = || image(1, 1).image;

    for (excerpt, expected) in [
        (base(), Kind::Text),
        (
            Excerpt {
                rtf: rtf(),
                ..base()
            },
            Kind::Rtf,
        ),
        (
            Excerpt {
                html: html(),
                rtf: rtf(),
                ..base()
            },
            Kind::Html,
        ),
        (
            Excerpt {
                html: html(),
                image: png(),
                ..base()
            },
            Kind::Image,
        ),
        (
            Excerpt {
                files: paths(),
                image: png(),
                ..base()
            },
            Kind::Files,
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
