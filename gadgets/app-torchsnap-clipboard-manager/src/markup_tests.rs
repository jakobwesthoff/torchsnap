// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Each input with the text it becomes.
fn check(convert: fn(&str) -> String, cases: &[(&str, &str)]) {
    for (input, expected) in cases {
        assert_eq!(convert(input), *expected, "{input:?}");
    }
}

#[test]
fn html_tags_become_spaces() {
    check(
        html_to_text,
        &[
            ("plain", "plain"),
            ("<p>one</p><p>two</p>", " one  two "),
            (r#"<a href="https://example.com">link</a>"#, " link "),
            (
                "<style>p { margin: 0 }</style>text",
                " p { margin: 0 } text",
            ),
        ],
    );
}

#[test]
fn the_five_basic_entities_are_decoded_once() {
    check(
        html_to_text,
        &[
            (
                "a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;",
                "a & b <c> \"d\" 'e'",
            ),
            ("&amp;lt;", "&lt;"),
            ("&lt;b&gt;", "<b>"),
        ],
    );
}

#[test]
fn broken_html_is_kept_as_text() {
    check(
        html_to_text,
        &[
            ("1 < 2", "1 < 2"),
            ("<b>bold</b> <unclosed", " bold  <unclosed"),
            ("fish & chips &nbsp; &", "fish & chips &nbsp; &"),
            ("> ü &ü", "> ü &ü"),
        ],
    );
}

#[test]
fn rtf_control_words_and_braces_go() {
    check(
        rtf_to_text,
        &[
            (r"{\rtf1\ansi\ansicpg1252 Hello}", "   Hello"),
            (r"one\par two\tab three", "one two three"),
            ("Mün\r\nchen", "München"),
            (r"a\fs-24 b", "a b"),
            (r"{\b bold}", " bold"),
        ],
    );
}

#[test]
fn rtf_hex_and_unicode_characters_are_decoded() {
    check(
        rtf_to_text,
        &[
            (r"M\'fcnchen Stra\'DFe", "München Straße"),
            // The character after `\uN` stands in for it in readers without
            // Unicode.
            (r"M\u252?nchen", "München"),
            (r"M\u252\'fcnchen", "München"),
            (r"\uc0\u252 ber", "über"),
            (r"\uc2\u26085??x", "日x"),
            // Numbers past 32767 are written as negative ones.
            (r"\u-257?", "\u{feff}"),
        ],
    );
}

#[test]
fn rtf_escaped_symbols_stand_for_themselves() {
    check(
        rtf_to_text,
        &[
            (r"a\\b \{c\}", "a\\b {c}"),
            (r"non\~breaking", "non breaking"),
            (r"well\_known", "well known"),
            (r"hy\-phen", "hyphen"),
            ("line\\\nbreak", "line break"),
        ],
    );
}

#[test]
fn broken_rtf_loses_only_what_it_cannot_read() {
    check(
        rtf_to_text,
        &[
            (r"end\", "end"),
            (r"bad\'zz hex", "bad  hex"),
            (r"cut\'f", "cut "),
            // Half of a surrogate pair, as for an emoji.
            (r"a\u-10179?b", "a b"),
            (r"a\u99999999999?b", "a b"),
        ],
    );
}
