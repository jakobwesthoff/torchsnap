// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn list(prefixes: &[&str]) -> Vec<String> {
    prefixes.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn symbols_at_either_end_pass() {
    for prefix in ["=", ":", "!", "gh ", "tpl:", "parcel ", "!g", " x", "a1="] {
        check_shape(&list(&[prefix])).unwrap_or_else(|e| panic!("{prefix:?}: {e}"));
    }
    check_shape(&list(&[":", "=", "!"])).expect("several pass");
    check_shape(&[]).expect("none is fine");
}

#[test]
fn an_accent_a_selector_or_a_joiner_does_not_make_an_end_a_symbol() {
    for prefix in [
        "cafe\u{301}",
        "pass\u{fe0f}",
        "\u{200c}pass",
        "\u{200d}pass",
        "\u{301}pass",
        "pass\u{200c}",
    ] {
        assert_eq!(
            check_shape(&list(&[prefix])),
            Err(PrefixProblem::PlainTyping {
                prefix: prefix.into()
            }),
            "{prefix:?}"
        );
    }
}

#[test]
fn a_symbol_with_a_selector_still_counts_as_a_symbol() {
    check_shape(&list(&["=\u{fe0f}"])).expect("the base is `=`");
    check_shape(&list(&["a=\u{301}"])).expect("the base of the last grapheme is `=`");
}

#[test]
fn plain_typing_is_refused() {
    for prefix in ["g", "pass", "1", "a1b"] {
        assert_eq!(
            check_shape(&list(&[prefix])),
            Err(PrefixProblem::PlainTyping {
                prefix: prefix.into()
            }),
            "{prefix}"
        );
    }
}

#[test]
fn empty_and_blank_are_refused() {
    assert_eq!(
        check_shape(&list(&[""])),
        Err(PrefixProblem::Empty { prefix: "".into() })
    );
    assert_eq!(
        check_shape(&list(&[" "])),
        Err(PrefixProblem::Blank { prefix: " ".into() })
    );
}

#[test]
fn a_prefix_the_cleaning_changes_is_refused() {
    assert_eq!(
        check_shape(&list(&["=\u{200b}"])),
        Err(PrefixProblem::ChangedByCleaning {
            prefix: "=\u{200b}".into(),
            cleaned: "=".into()
        })
    );
    assert!(matches!(
        check_shape(&list(&["\u{200b}"])),
        Err(PrefixProblem::ChangedByCleaning { .. })
    ));
}

#[test]
fn eight_characters_pass_and_nine_do_not() {
    check_shape(&list(&["abcdefg="])).expect("eight");
    assert_eq!(
        check_shape(&list(&["abcdefgh="])),
        Err(PrefixProblem::TooManyChars {
            prefix: "abcdefgh=".into()
        })
    );
}

#[test]
fn eight_characters_in_seventeen_bytes_are_refused() {
    let prefix = "😀😀😀😀😀😀😀😀"; // 8 characters, 32 bytes
    assert_eq!(prefix.chars().count(), 8);
    assert_eq!(
        check_shape(&list(&[prefix])),
        Err(PrefixProblem::TooManyBytes {
            prefix: prefix.into()
        })
    );
    check_shape(&list(&["😀😀😀😀"])).expect("sixteen bytes pass");
    // Five characters that need 17 bytes: the byte limit alone refuses.
    let five_chars = "😀😀😀😀=";
    assert_eq!((five_chars.chars().count(), five_chars.len()), (5, 17));
    assert_eq!(
        check_shape(&list(&[five_chars])),
        Err(PrefixProblem::TooManyBytes {
            prefix: five_chars.into()
        })
    );
    check_shape(&list(&["😀😀😀="])).expect("thirteen bytes pass");
    check_shape(&list(&["😀😀😀😀"])).expect("sixteen bytes pass");
}

#[test]
fn a_prefix_used_twice_is_refused() {
    assert_eq!(
        check_shape(&list(&[":", "=", ":"])),
        Err(PrefixProblem::Duplicate { prefix: ":".into() })
    );
}

#[test]
fn a_prefix_under_a_bundled_one_is_refused() {
    assert_eq!(
        check_against_bundled(&list(&[":s"]), &list(&[":"])),
        Err(PrefixProblem::UnderBundled {
            prefix: ":s".into(),
            bundled: ":".into()
        })
    );
}

#[test]
fn other_prefixes_and_the_bundled_one_itself_pass() {
    check_against_bundled(&list(&["x:", "s:"]), &list(&[":", "="])).expect("not under");
    check_against_bundled(&list(&[":"]), &list(&[":"])).expect("equal is the tie rule");
    check_against_bundled(&list(&[":s"]), &[]).expect("nothing bundled");
    check_against_bundled(&[], &list(&[":"])).expect("no prefixes");
}

#[test]
fn the_problem_names_the_prefix() {
    let text = PrefixProblem::UnderBundled {
        prefix: ":s".into(),
        bundled: ":".into(),
    }
    .to_string();
    assert!(text.contains("`:s`") && text.contains("`:`"), "{text}");
}

// ----- views ---------------------------------------------------

fn view(name: &str, prefix: Option<&str>) -> ViewInfo {
    ViewInfo::new(name, prefix.map(str::to_owned), false)
}

#[test]
fn each_view_rule_refuses_with_its_reason() {
    let other = PrefixContext::Other(std::sync::Arc::from([":".to_owned()]));
    let cases: Vec<(&str, Vec<String>, Vec<ViewInfo>, ViewProblem)> = vec![
        (
            "empty name",
            vec![],
            vec![view("", None)],
            ViewProblem::BlankName {
                name: String::new(),
            },
        ),
        (
            "blank name",
            vec![],
            vec![view(" \u{200b}", None)],
            ViewProblem::BlankName {
                name: " \u{200b}".into(),
            },
        ),
        (
            "name outside the id rule",
            vec![],
            vec![view("Bad_Name", None)],
            ViewProblem::InvalidName {
                name: "Bad_Name".into(),
            },
        ),
        (
            "duplicate name",
            vec![],
            vec![view("calc", None), view("calc", Some("="))],
            ViewProblem::DuplicateName {
                name: "calc".into(),
            },
        ),
        (
            "plain typing",
            vec![],
            vec![view("calc", Some("g"))],
            ViewProblem::Prefix(PrefixProblem::PlainTyping { prefix: "g".into() }),
        ),
        (
            "plain word",
            vec![],
            vec![view("calc", Some("pass"))],
            ViewProblem::Prefix(PrefixProblem::PlainTyping {
                prefix: "pass".into(),
            }),
        ),
        (
            "digit",
            vec![],
            vec![view("calc", Some("1"))],
            ViewProblem::Prefix(PrefixProblem::PlainTyping { prefix: "1".into() }),
        ),
        (
            "nine characters",
            vec![],
            vec![view("calc", Some("123456789="))],
            ViewProblem::Prefix(PrefixProblem::TooManyChars {
                prefix: "123456789=".into(),
            }),
        ),
        (
            "seventeen bytes",
            vec![],
            vec![view("calc", Some("😀😀😀😀="))],
            ViewProblem::Prefix(PrefixProblem::TooManyBytes {
                prefix: "😀😀😀😀=".into(),
            }),
        ),
        (
            "equal to an own search prefix",
            vec!["=".into()],
            vec![view("calc", Some("="))],
            ViewProblem::Prefix(PrefixProblem::Duplicate { prefix: "=".into() }),
        ),
        (
            "two views with one prefix",
            vec![],
            vec![view("calc", Some("=")), view("entry", Some("="))],
            ViewProblem::Prefix(PrefixProblem::Duplicate { prefix: "=".into() }),
        ),
        (
            "under a bundled prefix",
            vec![],
            vec![view("calc", Some(":s"))],
            ViewProblem::Prefix(PrefixProblem::UnderBundled {
                prefix: ":s".into(),
                bundled: ":".into(),
            }),
        ),
    ];
    for (case, search, views, problem) in cases {
        assert_eq!(
            check_views(&search, &views, Some(&other)),
            Err(problem),
            "{case}"
        );
    }
}

#[test]
fn good_view_prefixes_pass() {
    let other = PrefixContext::Other(std::sync::Arc::from(["=".to_owned()]));
    let views = [
        view("colon", Some(":")),
        view("bang", Some("!")),
        view("github", Some("gh ")),
        view("template", Some("tpl:")),
        view("plain", None),
    ];
    check_views(&[], &views, Some(&other)).expect("every rule holds");
    check_views(
        &["x:".to_owned()],
        &[view("calc", Some("="))],
        Some(&PrefixContext::Bundled),
    )
    .expect("a bundled gadget's prefix is the reference");
    check_views(&[], &[view("calc", Some("="))], Some(&other))
        .expect("equal to a bundled prefix is the tie rule");
    check_views(&[], &[], None).expect("no views");
}

/// The names of the views the app itself defines, found by their
/// `const NAME` in the sources, follow the rule gadget views must.
#[test]
fn every_native_view_name_follows_the_id_rule() {
    fn scan(dir: &std::path::Path, names: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("the directory reads") {
            let path = entry.expect("the entry reads").path();
            if path.is_dir() {
                scan(&path, names);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).expect("the source reads");
                for line in text.lines() {
                    if let Some(rest) = line.trim().strip_prefix("const NAME: &'static str = \"")
                        && let Some(name) = rest.strip_suffix("\";")
                    {
                        names.push(name.to_owned());
                    }
                }
            }
        }
    }
    let mut names = Vec::new();
    scan(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../torchsnap-core/src"),
        &mut names,
    );
    assert!(names.contains(&"history".to_owned()), "{names:?}");
    for name in names {
        validate_entry_id("view", &name).unwrap_or_else(|error| panic!("{error}"));
    }
}

#[test]
fn a_view_problem_names_the_view() {
    let text = ViewProblem::DuplicateName {
        name: "calc".into(),
    }
    .to_string();
    assert!(text.contains("`calc`"), "{text}");
}

#[test]
fn a_view_title_is_cleaned_cut_and_dropped_when_it_shows_nothing() {
    assert_eq!(
        shown_view_title(Some("Calc\u{0007}ulator".into())).as_deref(),
        Some("Calculator")
    );
    assert_eq!(shown_view_title(Some(" \u{200d} ".into())), None);
    assert_eq!(shown_view_title(Some(String::new())), None);
    assert_eq!(shown_view_title(None), None);
    let long = "x".repeat(MAX_VIEW_TITLE_CHARS + 5);
    let cut = shown_view_title(Some(long)).expect("a long title is kept, cut");
    assert_eq!(cut.chars().count(), MAX_VIEW_TITLE_CHARS);
    assert!(cut.ends_with('…'));
    let exact = "y".repeat(MAX_VIEW_TITLE_CHARS);
    assert_eq!(shown_view_title(Some(exact.clone())), Some(exact));
}
