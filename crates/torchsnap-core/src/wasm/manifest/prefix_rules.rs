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

use torchsnap_gadget_ui::ui::{clean_text, is_blank};

/// The prefixes of the gadgets that ship with the app, filled by the loader
/// while it loads them and read when a gadget is enabled.
pub type BundledPrefixes = std::sync::Arc<std::sync::RwLock<Vec<String>>>;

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
        let first = prefix.chars().next().expect("checked non-empty");
        let last = prefix.chars().next_back().expect("checked non-empty");
        if first.is_alphanumeric() && last.is_alphanumeric() {
            return Err(problem(|prefix| PrefixProblem::PlainTyping { prefix }));
        }
        if prefixes[..index].contains(prefix) {
            return Err(problem(|prefix| PrefixProblem::Duplicate { prefix }));
        }
    }
    Ok(())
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
}
