// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_manifest::test_support::gid;

fn protected() -> Vec<ProtectedName> {
    vec![
        ProtectedName::new(None, "Torchsnap"),
        ProtectedName::new(None, "Clipboard"),
        ProtectedName::new(None, "App Launcher"),
        ProtectedName::new(None, "System Settings"),
        ProtectedName::new(Some(&gid("app-torchsnap-calculator")), "Calculator"),
        ProtectedName::new(Some(&gid("weather")), "Weather & Time"),
    ]
}

fn check(name: &str) -> Result<(), DisplayNameError> {
    check_display_name(name, &gid("mine"), &protected())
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
    assert_eq!(
        check(&"a".repeat(41)),
        Err(DisplayNameError::TooLong { limit: 40 })
    );
    // A family emoji is one grapheme of several code points.
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
    assert_eq!(check(&family.repeat(40)), Ok(()));
    assert_eq!(
        check(&family.repeat(41)),
        Err(DisplayNameError::TooLong { limit: 40 })
    );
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
        check_display_name("Calculator", &gid("app-torchsnap-calculator"), &list),
        Ok(())
    );
    assert_eq!(
        check_display_name("CALCULATOR", &gid("app-torchsnap-calculator"), &list),
        Ok(())
    );
    // Another id may not take it.
    assert!(check_display_name("Calculator", &gid("calculator-2"), &list).is_err());
}

#[test]
fn an_empty_list_leaves_only_the_shape_rules() {
    assert_eq!(check_display_name("Torchsnap", &gid("x"), &[]), Ok(()));
    assert_eq!(
        check_display_name("", &gid("x"), &[]),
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
        DisplayNameError::TooLong { limit: 40 }.to_string(),
        "the name is longer than 40 characters"
    );
    assert_eq!(
        DisplayNameError::Unclean.to_string(),
        "the name has control, direction or invisible characters"
    );
    assert_eq!(DisplayNameError::Blank.to_string(), "the name is empty");
}
