// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rule a gadget's display name must pass. Settings, the install
//! review and the launcher show the name as the gadget's identity, so a
//! name that reads as "Torchsnap", as a bundled gadget or as another
//! installed gadget would let a gadget pass for one it is not.

use unicode_normalization::char::is_combining_mark;
use unicode_security::confusable_detection::skeleton;
use unicode_segmentation::UnicodeSegmentation;

use torchsnap_gadget_ui::ui::{clean_text, is_blank};

/// The most graphemes a display name may have.
const MAX_NAME_GRAPHEMES: usize = 40;

/// A name a gadget may not take: Torchsnap's own, a native or bundled
/// gadget's, or an installed gadget's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedName {
    /// The gadget that owns the name. A gadget does not collide with its
    /// own entry, so a bundled gadget passes its own check.
    owner: Option<String>,
    name: String,
}

impl ProtectedName {
    pub fn new(owner: Option<&str>, name: &str) -> Self {
        Self {
            owner: owner.map(str::to_owned),
            name: name.to_owned(),
        }
    }
}

/// The rule a name broke.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DisplayNameError {
    #[error("the name is empty")]
    Blank,
    #[error("the name has control, direction or invisible characters")]
    Unclean,
    #[error("the name is longer than {MAX_NAME_GRAPHEMES} characters")]
    TooLong,
    #[error("the name looks like {with:?}")]
    Collides { with: String },
}

/// The names no gadget may take before any gadget has loaded: the app's
/// and the native gadgets'.
pub fn fixed_protected_names() -> Vec<ProtectedName> {
    std::iter::once("Torchsnap")
        .chain(crate::gadgets::native_gadget_labels())
        .map(|name| ProtectedName::new(None, name))
        .collect()
}

/// What two names look like to a reader: confusable characters mapped to
/// one prototype (UTS #39 skeleton), case folded, spaces and combining
/// marks removed, so `Tоrch snap` with a Cyrillic `о` equals `torchsnap`.
///
/// The skeleton runs before the folding and again after it. Its table maps
/// some capitals that folding would turn into another letter first: a
/// capital `I` reads as a lowercase `l` in the system font and maps to
/// it, where its lowercase `i` would not. The second pass maps what only
/// the folded name holds. The skeleton's output is decomposed, so a mark
/// such as a dot below is a character of its own and is dropped.
fn look(name: &str) -> String {
    let folded = skeleton(name).collect::<String>().to_lowercase();
    skeleton(&folded)
        .collect::<String>()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !is_combining_mark(*c))
        .collect()
}

/// Check the display name of gadget `own_id` against `protected`.
///
/// The name has to survive text cleaning unchanged, show something, fit
/// in 40 graphemes and not look like any protected name that another
/// gadget owns.
pub fn check_display_name(
    name: &str,
    own_id: &str,
    protected: &[ProtectedName],
) -> Result<(), DisplayNameError> {
    if is_blank(name) {
        return Err(DisplayNameError::Blank);
    }
    if clean_text(name) != name {
        return Err(DisplayNameError::Unclean);
    }
    if name.graphemes(true).count() > MAX_NAME_GRAPHEMES {
        return Err(DisplayNameError::TooLong);
    }

    let looks = look(name);
    for other in protected {
        if other.owner.as_deref() == Some(own_id) {
            continue;
        }
        if look(&other.name) == looks {
            return Err(DisplayNameError::Collides {
                with: other.name.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protected() -> Vec<ProtectedName> {
        vec![
            ProtectedName::new(None, "Torchsnap"),
            ProtectedName::new(None, "Clipboard"),
            ProtectedName::new(None, "App Launcher"),
            ProtectedName::new(None, "System Settings"),
            ProtectedName::new(Some("calculator"), "Calculator"),
            ProtectedName::new(Some("weather"), "Weather & Time"),
        ]
    }

    fn check(name: &str) -> Result<(), DisplayNameError> {
        check_display_name(name, "mine", &protected())
    }

    #[test]
    fn plain_names_pass() {
        for name in ["Hello World", "Emoji Picker", "Wetter", "A", "Zeit & Datum"] {
            assert_eq!(check(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn a_name_that_cleaning_changes_is_refused() {
        for name in [
            "Hello\u{7}World",
            "Hello\u{202e}World",
            "Hello\u{200b}World",
            "Line\nBreak",
            "Tab\tName",
        ] {
            assert_eq!(check(name), Err(DisplayNameError::Unclean), "{name:?}");
        }
    }

    #[test]
    fn a_blank_name_is_refused() {
        for name in ["", "   ", "\u{200d}"] {
            assert_eq!(check(name), Err(DisplayNameError::Blank), "{name:?}");
        }
    }

    #[test]
    fn a_name_is_at_most_40_graphemes() {
        assert_eq!(check(&"a".repeat(40)), Ok(()));
        assert_eq!(check(&"a".repeat(41)), Err(DisplayNameError::TooLong));
        // A family emoji is one grapheme of several code points.
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(check(&family.repeat(40)), Ok(()));
        assert_eq!(check(&family.repeat(41)), Err(DisplayNameError::TooLong));
    }

    #[test]
    fn a_name_that_reads_as_torchsnap_is_refused() {
        for name in [
            "Torchsnap",
            "torchsnap",
            "TORCHSNAP",
            "tORCHSNAP",
            "Torch snap",
            "Torch  Snap",
            // Cyrillic o, Greek omicron and a Latin small capital.
            "T\u{43e}rchsnap",
            "T\u{3bf}rchsnap",
            "Torchsnaρ",
            // A digit one for a lowercase l and a zero for an o.
            "T0rchsnap",
        ] {
            let result = check(name);
            assert!(
                matches!(result, Err(DisplayNameError::Collides { .. })),
                "{name:?} gave {result:?}"
            );
        }
    }

    #[test]
    fn a_name_that_reads_as_a_protected_gadget_is_refused_and_names_it() {
        let cases = [
            ("CALCULATOR", "Calculator"),
            ("Ca1culator", "Calculator"),
            ("\u{441}alculator", "Calculator"),
            ("Clipboard", "Clipboard"),
            ("clip board", "Clipboard"),
            ("System Settings", "System Settings"),
            ("App Launcher", "App Launcher"),
            // A capital I reads as a lowercase l in the system font; the
            // skeleton maps it so only before the name is folded.
            ("CaIculator", "Calculator"),
            ("CIipboard", "Clipboard"),
            // A combining dot below is a mark on a letter, not a letter.
            ("To\u{323}rchsnap", "Torchsnap"),
        ];
        // Every case is checked, so one that passes does not hide the next.
        let wrong: Vec<String> = cases
            .into_iter()
            .filter_map(|(name, other)| {
                let expected = Err(DisplayNameError::Collides {
                    with: other.to_owned(),
                });
                let result = check(name);
                (result != expected).then(|| format!("{name:?} gave {result:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_names_of_torchsnap_and_its_own_gadgets_do_not_look_alike() {
        let bundled = ["Calculator", "Emoji Picker", "Bangs", "Open URL", "Awake"];
        let names: Vec<String> = fixed_protected_names()
            .into_iter()
            .map(|protected| protected.name)
            .chain(bundled.map(str::to_owned))
            .collect();
        for (index, name) in names.iter().enumerate() {
            for other in &names[index + 1..] {
                assert_ne!(look(name), look(other), "{name:?} and {other:?}");
            }
        }
    }

    #[test]
    fn a_gadget_does_not_collide_with_its_own_entry() {
        let list = protected();
        assert_eq!(
            check_display_name("Calculator", "calculator", &list),
            Ok(())
        );
        assert_eq!(
            check_display_name("CALCULATOR", "calculator", &list),
            Ok(())
        );
        // Another id may not take it.
        assert!(check_display_name("Calculator", "calculator-2", &list).is_err());
    }

    #[test]
    fn an_empty_list_leaves_only_the_shape_rules() {
        assert_eq!(check_display_name("Torchsnap", "x", &[]), Ok(()));
        assert_eq!(
            check_display_name("", "x", &[]),
            Err(DisplayNameError::Blank)
        );
    }

    #[test]
    fn the_refusal_says_which_rule_it_is() {
        assert_eq!(
            DisplayNameError::Collides {
                with: "Torchsnap".into()
            }
            .to_string(),
            "the name looks like \"Torchsnap\""
        );
        assert_eq!(
            DisplayNameError::TooLong.to_string(),
            "the name is longer than 40 characters"
        );
        assert_eq!(
            DisplayNameError::Unclean.to_string(),
            "the name has control, direction or invisible characters"
        );
        assert_eq!(DisplayNameError::Blank.to_string(), "the name is empty");
    }
}
