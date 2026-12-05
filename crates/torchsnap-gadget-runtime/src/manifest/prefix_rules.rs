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
use torchsnap_ui_kit::text::{clean_text, is_blank};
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
    #[error("the prefix `{prefix}` is longer than {limit} characters")]
    TooLong { prefix: String, limit: usize },
    #[error("the prefix `{prefix}` is longer than {limit} bytes")]
    TooLarge { prefix: String, limit: usize },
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
            return Err(problem(|prefix| PrefixProblem::TooLong {
                prefix,
                limit: MAX_PREFIX_CHARS,
            }));
        }
        if prefix.len() > MAX_PREFIX_BYTES {
            return Err(problem(|prefix| PrefixProblem::TooLarge {
                prefix,
                limit: MAX_PREFIX_BYTES,
            }));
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
#[path = "prefix_rules_tests.rs"]
mod tests;
