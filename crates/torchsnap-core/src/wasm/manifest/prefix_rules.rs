// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rules a search prefix must follow before the launcher routes a
//! query to a gadget behind it.
//!
//! A prefix is typed by the user, so plain typing must never reach a
//! gadget by accident: it is short, and it starts or ends with a
//! character that is neither a letter nor a digit (`=`, `:`, `!`,
//! `tpl:`, `gh `). Two further rules compare prefixes: within one
//! gadget each is used once, and a gadget that does not ship with the
//! app may not take a prefix that starts with a bundled gadget's.

use torchsnap_gadget_manifest::validate_entry_id;
use torchsnap_gadget_ui::ViewInfo;
use torchsnap_gadget_ui::ui::{clean_text, is_blank};
use unicode_segmentation::UnicodeSegmentation;

/// The prefixes of the gadgets that ship with the app, from the table of
/// `gadgets/bundled.toml`. They are reserved whether or not those gadgets
/// run.
pub type BundledPrefixes = std::sync::Arc<[String]>;

/// How a gadget's prefixes relate to the bundled ones.
#[derive(Debug, Clone)]
pub enum PrefixContext {
    /// The gadget ships with the app, so it is the reference.
    Bundled,
    /// The gadget does not ship with the app: none of its prefixes may
    /// start with a bundled one.
    Other(BundledPrefixes),
}

/// The longest prefix, in characters.
pub const MAX_PREFIX_CHARS: usize = 8;
/// The longest prefix, in bytes.
pub const MAX_PREFIX_BYTES: usize = 16;

/// Why a prefix is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrefixProblem {
    #[error("the prefix `{prefix}` is empty")]
    Empty { prefix: String },
    #[error("the prefix `{prefix}` is blank")]
    Blank { prefix: String },
    #[error(
        "the prefix `{prefix}` contains characters the launcher removes from text, \
         `{cleaned}` is what would be left"
    )]
    ChangedByCleaning { prefix: String, cleaned: String },
    #[error("the prefix `{prefix}` is longer than {MAX_PREFIX_CHARS} characters")]
    TooManyChars { prefix: String },
    #[error("the prefix `{prefix}` is longer than {MAX_PREFIX_BYTES} bytes")]
    TooManyBytes { prefix: String },
    #[error(
        "the prefix `{prefix}` starts and ends with a letter or digit, which plain typing \
         would reach; start or end it with a symbol, such as `{prefix}:`"
    )]
    PlainTyping { prefix: String },
    #[error("the prefix `{prefix}` is declared twice")]
    Duplicate { prefix: String },
    #[error(
        "the prefix `{prefix}` starts with the prefix `{bundled}` of a gadget that ships \
         with Torchsnap"
    )]
    UnderBundled { prefix: String, bundled: String },
}

/// Check the shape of every prefix and that none repeats.
pub fn check_shape(prefixes: &[String]) -> Result<(), PrefixProblem> {
    for (index, prefix) in prefixes.iter().enumerate() {
        let problem = |make: fn(String) -> PrefixProblem| make(prefix.clone());
        if prefix.is_empty() {
            return Err(problem(|prefix| PrefixProblem::Empty { prefix }));
        }
        let cleaned = clean_text(prefix);
        if &cleaned != prefix {
            return Err(PrefixProblem::ChangedByCleaning {
                prefix: prefix.clone(),
                cleaned,
            });
        }
        if is_blank(prefix) {
            return Err(problem(|prefix| PrefixProblem::Blank { prefix }));
        }
        if prefix.chars().count() > MAX_PREFIX_CHARS {
            return Err(problem(|prefix| PrefixProblem::TooManyChars { prefix }));
        }
        if prefix.len() > MAX_PREFIX_BYTES {
            return Err(problem(|prefix| PrefixProblem::TooManyBytes { prefix }));
        }
        if starts_and_ends_with_a_letter_or_digit(prefix) {
            return Err(problem(|prefix| PrefixProblem::PlainTyping { prefix }));
        }
        if prefixes[..index].contains(prefix) {
            return Err(problem(|prefix| PrefixProblem::Duplicate { prefix }));
        }
    }
    Ok(())
}

/// Whether the first and the last grapheme of `prefix` have a letter or
/// digit as their base character. The user types a grapheme, not a code
/// point, so `cafe` plus a combining accent is as plain as `cafe`.
/// Graphemes made only of accents, selectors or joiners show no base and
/// are left out, so they cannot turn an end into a symbol.
fn starts_and_ends_with_a_letter_or_digit(prefix: &str) -> bool {
    let mut bases = prefix
        .graphemes(true)
        .filter_map(|grapheme| grapheme.chars().next())
        .filter(|base| !is_extender(*base));
    let first = bases.next();
    let last = bases.next_back().or(first);
    matches!((first, last), (Some(first), Some(last))
        if first.is_alphanumeric() && last.is_alphanumeric())
}

/// A character that only decorates the one before it: a combining accent,
/// a variation selector 16 or a joiner.
fn is_extender(c: char) -> bool {
    matches!(
        c,
        '\u{200c}' | '\u{200d}' | '\u{fe0f}'
            | '\u{300}'..='\u{36f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}'
    )
}

/// Check that none of `prefixes` starts with the prefix of a gadget
/// that ships with the app. A prefix equal to a bundled one is the
/// launcher's tie rule, not a refusal here.
pub fn check_against_bundled(prefixes: &[String], bundled: &[String]) -> Result<(), PrefixProblem> {
    for prefix in prefixes {
        let under = bundled
            .iter()
            .find(|bundled| prefix.len() > bundled.len() && prefix.starts_with(bundled.as_str()));
        if let Some(bundled) = under {
            return Err(PrefixProblem::UnderBundled {
                prefix: prefix.clone(),
                bundled: bundled.clone(),
            });
        }
    }
    Ok(())
}

/// Why the views a gadget describes are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ViewProblem {
    #[error("a view's name `{name}` is blank")]
    BlankName { name: String },
    #[error(
        "the view name `{name}` is not valid: use lowercase letters, digits and hyphens between \
         them"
    )]
    InvalidName { name: String },
    #[error("the view name `{name}` is used twice")]
    DuplicateName { name: String },
    #[error(transparent)]
    Prefix(#[from] PrefixProblem),
}

/// The longest view title a Settings row shows, in characters.
pub const MAX_VIEW_TITLE_CHARS: usize = 40;

/// The title a view describes, as the host shows it: cleaned, cut with
/// an ellipsis past [`MAX_VIEW_TITLE_CHARS`], and none when it shows
/// nothing, so the view's name stands in.
pub fn shown_view_title(title: Option<String>) -> Option<String> {
    let cleaned = clean_text(&title?);
    if is_blank(&cleaned) {
        return None;
    }
    let mut graphemes = cleaned.graphemes(true);
    let kept: Vec<&str> = graphemes.by_ref().take(MAX_VIEW_TITLE_CHARS).collect();
    if graphemes.next().is_none() {
        return Some(cleaned);
    }
    let mut cut: String = kept[..MAX_VIEW_TITLE_CHARS - 1].concat();
    cut.push('…');
    Some(cut)
}

/// Check the views a gadget describes beside its search prefixes `search`:
/// every name shows something and is used once, and the view prefixes
/// follow the prefix rules together with the search prefixes, so a view
/// prefix equal to a search prefix or to another view's is a duplicate.
pub fn check_views(
    search: &[String],
    views: &[ViewInfo],
    context: Option<&PrefixContext>,
) -> Result<(), ViewProblem> {
    for (index, view) in views.iter().enumerate() {
        if view.name.is_empty() || is_blank(&clean_text(&view.name)) {
            return Err(ViewProblem::BlankName {
                name: view.name.clone(),
            });
        }
        if validate_entry_id("view", &view.name).is_err() {
            return Err(ViewProblem::InvalidName {
                name: view.name.clone(),
            });
        }
        if views[..index]
            .iter()
            .any(|earlier| earlier.name == view.name)
        {
            return Err(ViewProblem::DuplicateName {
                name: view.name.clone(),
            });
        }
    }
    let union: Vec<String> = search
        .iter()
        .cloned()
        .chain(views.iter().filter_map(|view| view.prefix.clone()))
        .collect();
    check_shape(&union)?;
    if let Some(PrefixContext::Other(bundled)) = context {
        check_against_bundled(&union, bundled)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
                        if let Some(rest) =
                            line.trim().strip_prefix("const NAME: &'static str = \"")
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
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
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
}
