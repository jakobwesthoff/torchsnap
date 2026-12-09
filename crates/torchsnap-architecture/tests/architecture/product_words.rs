// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The component crate stays free of the product.

use crate::dependencies::UI_MAY_USE;
use crate::syntax::*;
use crate::workspace::*;
use proc_macro2::Ident;
use std::collections::BTreeSet;
use syn::visit::{self, Visit};
use syn::{LitStr, Macro};

/// Words that tie a component to Torchsnap or to the React UI it was
/// ported from.
const PRODUCT_WORDS: &[&str] = &[
    "torchsnap",
    "gadget",
    "gadgets",
    "launcher",
    "react",
    "tailwind",
];

/// Where the ui crate may name the product: the test support is test
/// content, `lib.rs` states the crate's
/// contract, `assets.rs` names the decision about the embedded fonts and
/// icons, the standard theme is Torchsnap's palette and the doctest of
/// `released.rs` has to name the crate it imports.
const UI_WORD_EXEMPT: &[&str] = &[
    "src/test_support/",
    "src/theme/",
    "src/lib.rs",
    "src/assets.rs",
    "src/released.rs",
];

/// Whether `text` holds a product word as a whole word, case aside. The
/// name of a crate in `UI_MAY_USE`, as code spells it
/// (`torchsnap_markdown`), does not count.
fn has_product_word(text: &str) -> bool {
    let mut text = text.to_owned();
    for name in UI_MAY_USE {
        text = text.replace(&name.replace('-', "_"), "");
    }
    text.split(|c: char| !c.is_ascii_alphabetic())
        .any(|word| PRODUCT_WORDS.contains(&word.to_ascii_lowercase().as_str()))
}

/// The comments of Rust source `text`, one entry per line a comment
/// covers: its 1-based line and its text. syn drops the comments that are
/// no doc comments, and a product word in a comment ties a component to
/// the product as much as one in code does, so this rule reads them from
/// the text.
///
/// A scan, not a lexer: it knows what hides a `//` from being a comment
/// (string, raw string, byte string and char literals; a lifetime is no
/// char literal) and nested block comments, and nothing else.
fn comment_lines(text: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut comments = Vec::new();
    let mut line = 1;
    let mut at = 0;
    while at < chars.len() {
        match chars[at] {
            '\n' => {
                line += 1;
                at += 1;
            }
            '/' if chars.get(at + 1) == Some(&'/') => {
                let end = chars[at..]
                    .iter()
                    .position(|c| *c == '\n')
                    .map_or(chars.len(), |offset| at + offset);
                comments.push((line, chars[at..end].iter().collect()));
                at = end;
            }
            '/' if chars.get(at + 1) == Some(&'*') => {
                let mut depth = 0;
                let mut current = String::new();
                while at < chars.len() {
                    if chars[at] == '/' && chars.get(at + 1) == Some(&'*') {
                        depth += 1;
                        current.push_str("/*");
                        at += 2;
                    } else if chars[at] == '*' && chars.get(at + 1) == Some(&'/') {
                        depth -= 1;
                        current.push_str("*/");
                        at += 2;
                        if depth == 0 {
                            break;
                        }
                    } else if chars[at] == '\n' {
                        comments.push((line, std::mem::take(&mut current)));
                        line += 1;
                        at += 1;
                    } else {
                        current.push(chars[at]);
                        at += 1;
                    }
                }
                comments.push((line, current));
            }
            '"' => at = skip_string(&chars, at + 1, None, &mut line),
            '\'' => at = skip_char_literal(&chars, at),
            c if (c == 'r' || c == 'b' || c == 'c') && starts_a_token(&chars, at) => {
                match raw_string_opening(&chars, at) {
                    Some((hashes, body)) => at = skip_string(&chars, body, Some(hashes), &mut line),
                    None => at += 1,
                }
            }
            _ => at += 1,
        }
    }
    comments
}

/// Whether the character at `at` starts a token: no identifier character
/// before it.
fn starts_a_token(chars: &[char], at: usize) -> bool {
    at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '_')
}

/// When a raw string literal (`r"`, `br#"`, `cr##"`) starts at `at`, its
/// number of hashes and the index after its opening quote.
fn raw_string_opening(chars: &[char], at: usize) -> Option<(usize, usize)> {
    let mut index = at;
    if matches!(chars[index], 'b' | 'c') {
        index += 1;
    }
    if chars.get(index) != Some(&'r') {
        return None;
    }
    index += 1;
    let hashes = chars[index..].iter().take_while(|c| **c == '#').count();
    index += hashes;
    (chars.get(index) == Some(&'"')).then_some((hashes, index + 1))
}

/// The index after the string that starts at `body`. A raw string
/// (`raw_hashes` is its number of hashes) ends at a quote followed by as
/// many hashes and has no escapes. A plain string (`None`) ends at the
/// first quote that no backslash escapes.
fn skip_string(chars: &[char], body: usize, raw_hashes: Option<usize>, line: &mut usize) -> usize {
    let mut at = body;
    while at < chars.len() {
        match chars[at] {
            '\n' => *line += 1,
            '\\' if raw_hashes.is_none() => {
                if chars.get(at + 1) == Some(&'\n') {
                    *line += 1;
                }
                at += 1;
            }
            '"' => {
                let hashes = raw_hashes.unwrap_or(0);
                if chars[at + 1..].iter().take_while(|c| **c == '#').count() >= hashes {
                    return at + 1 + hashes;
                }
            }
            _ => {}
        }
        at += 1;
    }
    at
}

/// The index after the char literal at `at`, or after the lone `'` of a
/// lifetime or a label.
fn skip_char_literal(chars: &[char], at: usize) -> usize {
    match (chars.get(at + 1), chars.get(at + 2)) {
        // The character after the backslash is skipped, as `'\''` has a
        // quote there.
        (Some('\\'), _) => chars
            .get(at + 3..)
            .and_then(|rest| rest.iter().position(|c| *c == '\''))
            .map_or(at + 1, |offset| at + 4 + offset),
        (Some(_), Some('\'')) => at + 3,
        _ => at + 1,
    }
}

/// Finds the lines of Rust code, not comments, that hold a product word:
/// in an identifier (split at every non-letter, so `gadget_id` holds
/// `gadget`), in a string literal (a doc comment is one) and in the
/// tokens of a macro body that does not read as expressions.
#[derive(Default)]
struct ProductWordLines(BTreeSet<usize>);

impl ProductWordLines {
    fn scan_tokens(&mut self, tokens: &[Tok]) {
        for token in tokens {
            match token {
                Tok::Ident(text, line) | Tok::Literal(text, line) if has_product_word(text) => {
                    self.0.insert(*line);
                }
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for ProductWordLines {
    fn visit_ident(&mut self, ident: &'ast Ident) {
        if has_product_word(&ident.to_string()) {
            self.0.insert(line_of(ident.span()));
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast LitStr) {
        if has_product_word(&lit.value()) {
            self.0.insert(line_of(lit.span()));
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        visit_macro_body(self, mac, Self::scan_tokens);
    }
}

/// The lines of `text` (a file that is not a test file) that hold a
/// product word as a whole word, in code or in a comment, as `line:
/// text`.
fn product_word_lines(text: &str) -> Vec<String> {
    let mut lines = ProductWordLines::default();
    lines.visit_file(&parse_source(text, "the file"));
    for (line, comment) in comment_lines(text) {
        if has_product_word(&comment) {
            lines.0.insert(line);
        }
    }
    let source: Vec<&str> = text.lines().collect();
    lines
        .0
        .into_iter()
        .map(|line| format!("{line}: {}", source[line - 1].trim()))
        .collect()
}

#[test]
fn the_ui_crate_names_no_product_word_outside_its_demo_content() {
    let ui = crate_dir("torchsnap-ui");
    let mut violations = Vec::new();
    for file in rust_files(&ui.join("src")) {
        let relative = file
            .strip_prefix(&ui)
            .expect("the file is under the crate")
            .to_string_lossy()
            .into_owned();
        if is_test_file_name(&file)
            || UI_WORD_EXEMPT
                .iter()
                .any(|exempt| relative.starts_with(exempt))
        {
            continue;
        }
        for line in product_word_lines(&read(&file)) {
            violations.push(format!("{relative}:{line}"));
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}

mod planted {
    use super::*;

    #[test]
    fn a_product_word_in_the_ui_crate_is_caught_but_part_of_a_word_is_not() {
        assert_eq!(product_word_lines("// the launcher opens it").len(), 1);
        assert_eq!(product_word_lines("//! Torchsnap's components").len(), 1);
        assert_eq!(product_word_lines("// ported from React").len(), 1);
        assert_eq!(product_word_lines("// the Gadgets page").len(), 1);
        assert!(product_word_lines("// the strip reacts to the pointer").is_empty());
    }

    #[test]
    fn a_product_word_in_code_is_caught_in_a_name_a_string_and_a_macro_body() {
        let lines = |text: &str| product_word_lines(text);
        assert_eq!(
            lines("fn open(gadget_id: u8) {}"),
            ["1: fn open(gadget_id: u8) {}"]
        );
        assert_eq!(
            lines("fn f() {\n    let label = \"Open the launcher\";\n}"),
            ["2: let label = \"Open the launcher\";"]
        );
        assert_eq!(lines("odd! { => gadget() }"), ["1: odd! { => gadget() }"]);
        assert!(lines("fn open(id: u8) {\n    let label = \"Open\";\n}").is_empty());
    }

    #[test]
    fn a_product_word_in_a_block_comment_is_caught_on_its_own_line() {
        let text = "/* first\n   the launcher\n   last */\nfn f() {}";
        assert_eq!(product_word_lines(text), ["2: the launcher"]);
    }

    /// The ui crate names the crates of `UI_MAY_USE` in its imports, and
    /// only those names are exempt.
    #[test]
    fn a_crate_the_ui_crate_may_use_is_no_product_word() {
        assert!(product_word_lines("use torchsnap_markdown::{Block, Document};").is_empty());
        assert!(product_word_lines("//! Draws a [`torchsnap_markdown::Document`].").is_empty());
        assert_eq!(
            product_word_lines("use torchsnap_gadget_services::images::icons;").len(),
            1
        );
        assert_eq!(
            product_word_lines("use torchsnap_markdown::parse; // the launcher").len(),
            1
        );
    }

    #[test]
    fn a_comment_marker_in_a_literal_starts_no_comment() {
        let comments = |text: &str| -> Vec<String> {
            comment_lines(text)
                .into_iter()
                .map(|(_, text)| text)
                .collect()
        };
        assert_eq!(comments("let a = \"// no\"; // yes"), ["// yes"]);
        assert_eq!(
            comments("let a = \"say \\\"// no\\\"\"; // yes"),
            ["// yes"]
        );
        assert_eq!(
            comments("let a = r#\"// no \" // still no\"#; // yes"),
            ["// yes"]
        );
        assert_eq!(comments("let a = br\"// no\"; // yes"), ["// yes"]);
        assert_eq!(comments("let a = r\"\\\"; // yes"), ["// yes"]);
        assert_eq!(comments("let a = '\"'; // yes"), ["// yes"]);
        assert_eq!(comments("let a = '\\''; // yes"), ["// yes"]);
        assert_eq!(comments("fn f<'a>(x: &'a str) {} // yes"), ["// yes"]);
        assert_eq!(
            comments("/* a /* nested */ still */ code // yes"),
            ["/* a /* nested */ still */", "// yes"]
        );
        assert_eq!(comments("/// doc\n//! inner"), ["/// doc", "//! inner"]);
    }

    #[test]
    fn comment_lines_know_their_line_numbers() {
        let text = "let a = \"two\nlines\"; // third\n/* fourth\nfifth */\n// sixth\n";
        let lines: Vec<usize> = comment_lines(text)
            .into_iter()
            .map(|(line, _)| line)
            .collect();
        assert_eq!(lines, [2, 3, 4, 5]);
    }
}
