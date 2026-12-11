// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::str::FromStr;

use global_hotkey::hotkey::{Code, HotKey, Modifiers as HotKeyModifiers};

use gpui::OperatingSystem::{Linux, Mac};
use gpui::TestAppContext;

use super::*;

const CMD_SHIFT: Modifiers = Modifiers {
    command: true,
    shift: true,
    ..Modifiers::NONE
};

/// The key a test names by its accelerator name.
fn key(name: &str) -> PhysicalKey {
    PhysicalKey::from_name(name).unwrap_or_else(|| panic!("{name} names a key"))
}

/// The names the platform's key capture produces (`KeyCapture::key_name`).
pub(crate) const KEY_NAMES: &[&str] = &[
    "A",
    "M",
    "Z",
    "0",
    "5",
    "9",
    "Backquote",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Comma",
    "Period",
    "Slash",
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "Escape",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowDown",
    "ArrowUp",
    "F1",
    "F5",
    "F12",
    "F20",
    "Numpad0",
    "Numpad9",
];

// ----- keys and their names -----

/// Every key, so a test can walk all of them. The match makes a new
/// variant a compile error here until it is added to the list.
fn every_key() -> Vec<PhysicalKey> {
    let listed = |key: PhysicalKey| match key {
        PhysicalKey::Letter(_)
        | PhysicalKey::Digit(_)
        | PhysicalKey::Function(_)
        | PhysicalKey::NumpadDigit(_)
        | PhysicalKey::NumpadDecimal
        | PhysicalKey::NumpadMultiply
        | PhysicalKey::NumpadAdd
        | PhysicalKey::NumpadSubtract
        | PhysicalKey::NumpadDivide
        | PhysicalKey::NumpadEnter
        | PhysicalKey::NumpadEqual
        | PhysicalKey::NumLock
        | PhysicalKey::Space
        | PhysicalKey::Enter
        | PhysicalKey::Tab
        | PhysicalKey::Backspace
        | PhysicalKey::Delete
        | PhysicalKey::Escape
        | PhysicalKey::Insert
        | PhysicalKey::Home
        | PhysicalKey::End
        | PhysicalKey::PageUp
        | PhysicalKey::PageDown
        | PhysicalKey::ArrowUp
        | PhysicalKey::ArrowDown
        | PhysicalKey::ArrowLeft
        | PhysicalKey::ArrowRight
        | PhysicalKey::Backquote
        | PhysicalKey::Minus
        | PhysicalKey::Equal
        | PhysicalKey::BracketLeft
        | PhysicalKey::BracketRight
        | PhysicalKey::Backslash
        | PhysicalKey::Semicolon
        | PhysicalKey::Quote
        | PhysicalKey::Comma
        | PhysicalKey::Period
        | PhysicalKey::Slash => key,
    };
    let numbered = ('A'..='Z')
        .map(PhysicalKey::Letter)
        .chain((0..=9).map(PhysicalKey::Digit))
        .chain((1..=24).map(PhysicalKey::Function))
        .chain((0..=9).map(PhysicalKey::NumpadDigit));
    numbered.chain(NAMED_KEYS).map(listed).collect()
}

#[test]
fn every_key_round_trips_through_its_name() {
    let keys = every_key();
    assert_eq!(keys.len(), 26 + 10 + 24 + 10 + NAMED_KEYS.len());
    for key in keys {
        assert_eq!(
            PhysicalKey::from_name(key.name()),
            Some(key),
            "{}",
            key.name()
        );
        assert_eq!(key.to_string(), key.name());
    }
}

#[test]
fn every_captured_name_reads_as_a_key_that_writes_it_back() {
    for name in KEY_NAMES {
        assert_eq!(key(name).name(), *name);
    }
}

#[test]
fn a_name_outside_the_vocabulary_is_no_key() {
    for name in [
        "", "a", "k", "F0", "F25", "F01", "FA", "Fn", "Numpad10", "KeyA", "Digit1", "AA", "escape",
    ] {
        assert_eq!(PhysicalKey::from_name(name), None, "{name}");
    }
}

/// The accelerator settings files hold for a combination: the modifier
/// tokens in the order Control, Alt, Shift, Super, then the key's name,
/// joined by `+`.
fn accelerator_from_names(modifiers: Modifiers, name: &str) -> String {
    let held = [
        (modifiers.control, "Control"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
        (modifiers.command, "Super"),
    ];
    let mut parts: Vec<&str> = held
        .into_iter()
        .filter_map(|(held, token)| held.then_some(token))
        .collect();
    parts.push(name);
    parts.join("+")
}

#[test]
fn a_combination_is_stored_as_the_accelerator_settings_hold() {
    let every = Modifiers {
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    for name in KEY_NAMES {
        let sets = [
            Modifiers::NONE,
            Modifiers::CONTROL,
            Modifiers::ALT,
            Modifiers::SHIFT,
            Modifiers::COMMAND,
            CMD_SHIFT,
            every,
        ];
        for modifiers in sets {
            assert_eq!(
                Combo::new(modifiers, key(name)).accelerator(),
                accelerator_from_names(modifiers, name)
            );
        }
    }
}

// ----- the accelerator string -----

#[test]
fn accelerators_keep_the_order_control_alt_shift_super_key() {
    let all = Modifiers {
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    let control_alt = Modifiers {
        control: true,
        alt: true,
        ..Modifiers::NONE
    };
    let cases = [
        (Combo::new(control_alt, key("Space")), "Control+Alt+Space"),
        (Combo::new(CMD_SHIFT, key("V")), "Shift+Super+V"),
        (Combo::new(Modifiers::COMMAND, key("5")), "Super+5"),
        (Combo::key(key("F5")), "F5"),
        (Combo::new(Modifiers::ALT, key("ArrowUp")), "Alt+ArrowUp"),
        (
            Combo::new(all, key("Backquote")),
            "Control+Alt+Shift+Super+Backquote",
        ),
        (Combo::new(Modifiers::SHIFT, key("F12")), "Shift+F12"),
    ];
    for (combo, expected) in cases {
        assert_eq!(combo.accelerator(), expected);
    }
}

fn parse_code(name: &str) -> Code {
    let code = match name.len() {
        1 if name.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{name}"),
        1 => format!("Digit{name}"),
        _ => name.to_owned(),
    };
    Code::from_str(&code).unwrap_or_else(|_| panic!("{code} is not a key code"))
}

#[test]
fn every_captured_key_name_round_trips_through_hotkey_from_str() {
    let modifiers = Modifiers {
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    for name in KEY_NAMES {
        let accelerator = Combo::new(modifiers, key(name)).accelerator();
        let hotkey = HotKey::from_str(&accelerator)
            .unwrap_or_else(|error| panic!("{accelerator} does not parse: {error}"));
        assert_eq!(hotkey.key, parse_code(name), "{accelerator}");
        assert_eq!(
            hotkey.mods,
            HotKeyModifiers::CONTROL
                | HotKeyModifiers::ALT
                | HotKeyModifiers::SHIFT
                | HotKeyModifiers::SUPER,
            "{accelerator}"
        );
    }
}

#[test]
fn each_modifier_round_trips_alone() {
    let cases = [
        (Modifiers::CONTROL, HotKeyModifiers::CONTROL),
        (Modifiers::ALT, HotKeyModifiers::ALT),
        (Modifiers::SHIFT, HotKeyModifiers::SHIFT),
        (Modifiers::COMMAND, HotKeyModifiers::SUPER),
    ];
    for (modifiers, expected) in cases {
        let hotkey = HotKey::from_str(&Combo::new(modifiers, key("K")).accelerator())
            .expect("a modifier and a letter parse");
        assert_eq!(hotkey.mods, expected);
    }
}

// ----- what counts as complete -----

#[test]
fn ctrl_alt_or_cmd_with_a_key_is_complete() {
    let control_alt = Modifiers {
        control: true,
        alt: true,
        ..Modifiers::NONE
    };
    for modifiers in [
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::COMMAND,
        CMD_SHIFT,
        control_alt,
    ] {
        assert!(
            Combo::new(modifiers, key("K")).is_complete(),
            "{modifiers:?}"
        );
    }
}

#[test]
fn function_keys_are_complete_alone() {
    for name in ["F1", "F5", "F12", "F24"] {
        assert!(Combo::key(key(name)).is_complete(), "{name}");
    }
}

#[test]
fn shift_alone_or_nothing_is_not_enough() {
    assert!(!Combo::new(Modifiers::SHIFT, key("A")).is_complete());
    assert!(!Combo::key(key("A")).is_complete());
    assert!(!Combo::key(key("Space")).is_complete());
    assert!(!Combo::new(Modifiers::SHIFT, key("Enter")).is_complete());
}

#[test]
fn only_f1_to_f24_are_function_keys() {
    for name in ["F1", "F24"] {
        assert!(key(name).is_function(), "{name}");
    }
    for name in ["Home", "A", "1", "Numpad1"] {
        assert!(!key(name).is_function(), "{name}");
    }
}

// ----- caps -----

#[test]
fn a_combo_shows_modifier_glyphs_then_the_key() {
    let control_alt = Modifiers {
        control: true,
        alt: true,
        ..Modifiers::NONE
    };
    assert_eq!(Combo::new(CMD_SHIFT, key("V")).caps(Mac), ["⇧", "⌘", "V"]);
    assert_eq!(
        Combo::new(control_alt, key("Space")).caps(Mac),
        ["⌃", "⌥", "Space"]
    );
    assert_eq!(Combo::key(key("F5")).caps(Mac), ["F5"]);
    assert_eq!(
        Combo::new(Modifiers::COMMAND, key("ArrowUp")).caps(Mac),
        ["⌘", "↑"]
    );
    assert_eq!(
        Combo::new(Modifiers::COMMAND, key("Enter")).caps(Mac),
        ["⌘", "↵"]
    );
    assert_eq!(
        Combo::new(Modifiers::COMMAND, key("Backspace")).caps(Mac),
        ["⌘", "⌫"]
    );
}

#[test]
fn on_linux_the_modifiers_are_words_and_the_keys_keep_their_symbols() {
    let every = Modifiers {
        control: true,
        alt: true,
        shift: true,
        command: true,
    };
    assert_eq!(
        Combo::new(every, key("Z")).caps(Linux),
        ["Ctrl", "Alt", "Shift", "Super", "Z"]
    );
    assert_eq!(
        Combo::new(Modifiers::CONTROL, key("Backspace")).caps(Linux),
        ["Ctrl", "⌫"]
    );
    for name in [
        "Enter",
        "Delete",
        "Tab",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
    ] {
        let labels = key(name).labels();
        assert_eq!(labels.linux.cap, labels.mac.cap, "{name}");
    }
}

#[test]
fn the_page_keys_read_as_pgup_and_pgdn() {
    assert_eq!(Combo::key(key("PageUp")).caps(Mac), ["PgUp"]);
    assert_eq!(
        Combo::new(Modifiers::COMMAND, key("PageDown")).caps(Mac),
        ["⌘", "PgDn"]
    );
    assert_eq!(caps_of_accelerator("PageDown"), ["PgDn"]);
}

#[test]
fn a_punctuation_key_is_shown_as_its_character() {
    let cases = [
        ("Comma", ","),
        ("Minus", "-"),
        ("Equal", "="),
        ("Period", "."),
        ("Slash", "/"),
        ("Semicolon", ";"),
        ("Quote", "'"),
        ("Backquote", "`"),
        ("BracketLeft", "["),
        ("BracketRight", "]"),
        ("Backslash", "\\"),
    ];
    for (name, cap) in cases {
        assert_eq!(key(name).labels().mac.cap, cap, "{name}");
        assert_eq!(key(name).labels().linux.cap, cap, "{name}");
    }
    assert_eq!(
        Combo::new(Modifiers::COMMAND, key("Comma")).caps(Mac),
        ["⌘", ","]
    );
}

#[test]
fn letters_digits_and_function_keys_show_their_name() {
    for name in ["A", "Z", "0", "9", "F1", "F24", "Numpad5", "Home", "Space"] {
        assert_eq!(
            key(name).labels().mac,
            Label {
                cap: name,
                spoken: name
            }
        );
        assert_eq!(
            key(name).labels().linux,
            Label {
                cap: name,
                spoken: name
            }
        );
    }
}

#[test]
fn every_system_but_macos_reads_the_linux_labels() {
    let labels = key("Enter").labels();
    assert_eq!(labels.on(Mac), labels.mac);
    assert_eq!(labels.on(Linux), labels.linux);
    assert_eq!(labels.on(gpui::OperatingSystem::Windows), labels.linux);
}

#[test]
fn a_stored_accelerator_shows_the_same_caps() {
    assert_eq!(
        caps_of_accelerator("Control+Alt+Space"),
        ["⌃", "⌥", "Space"]
    );
    assert_eq!(caps_of_accelerator("Shift+Super+V"), ["⇧", "⌘", "V"]);
    assert_eq!(caps_of_accelerator("F5"), ["F5"]);
}

#[test]
fn an_empty_or_blank_accelerator_has_no_caps_and_no_words() {
    assert!(caps_of_accelerator("").is_empty());
    assert!(caps_of_accelerator("  ").is_empty());
    assert_eq!(spoken_of_accelerator(""), "");
    assert_eq!(spoken_of_accelerator("  "), "");
}

#[test]
fn other_modifier_spellings_in_a_stored_accelerator_resolve_like_the_parser() {
    assert_eq!(caps_of_accelerator("CmdOrCtrl+Shift+V"), ["⇧", "⌘", "V"]);
    assert_eq!(caps_of_accelerator("ctrl+option+k"), ["⌃", "⌥", "K"]);
    assert_eq!(caps_of_accelerator("Command+Escape"), ["⌘", "Esc"]);
}

#[test]
fn a_hand_edited_token_no_key_is_named_by_shows_and_is_said_as_written() {
    assert_eq!(caps_of_accelerator("Super+MediaPlay"), ["⌘", "MediaPlay"]);
    assert_eq!(caps_of_accelerator("Alt+escape"), ["⌥", "escape"]);
    assert_eq!(
        spoken_of_accelerator("Super+MediaPlay"),
        "Command MediaPlay"
    );
    assert_eq!(spoken_of_accelerator("ctrl+option+k"), "Control Option K");
}

// ----- spoken -----

#[test]
fn the_short_names_and_punctuation_are_said_in_full() {
    let cases = [
        ("Escape", "Esc", "Escape"),
        ("PageUp", "PgUp", "Page Up"),
        ("PageDown", "PgDn", "Page Down"),
        ("Comma", ",", "Comma"),
        ("Delete", "⌦", "Forward Delete"),
        ("BracketLeft", "[", "Left Bracket"),
        ("Space", "Space", "Space"),
        ("F5", "F5", "F5"),
    ];
    for (name, cap, spoken) in cases {
        assert_eq!(key(name).labels().mac, Label { cap, spoken }, "{name}");
    }
}

#[test]
fn a_combo_is_spoken_modifiers_in_menu_order_then_the_key() {
    let spoken = |modifiers, name| Combo::new(modifiers, key(name)).spoken(Mac);
    assert_eq!(spoken(Modifiers::NONE, "Enter"), "Return");
    assert_eq!(spoken(Modifiers::COMMAND, "Enter"), "Command Return");
    assert_eq!(spoken(CMD_SHIFT, "R"), "Shift Command R");
    assert_eq!(spoken(Modifiers::COMMAND, "Backspace"), "Command Delete");
    assert_eq!(spoken(Modifiers::COMMAND, "Comma"), "Command Comma");
    assert_eq!(spoken(Modifiers::NONE, "ArrowUp"), "Up Arrow");
    assert_eq!(spoken(Modifiers::NONE, "PageUp"), "Page Up");
    assert_eq!(spoken(Modifiers::NONE, "Escape"), "Escape");
}

#[test]
fn on_linux_a_combo_is_spoken_in_the_words_of_linux() {
    let spoken = |modifiers, name| Combo::new(modifiers, key(name)).spoken(Linux);
    assert_eq!(spoken(Modifiers::NONE, "Enter"), "Enter");
    assert_eq!(spoken(Modifiers::CONTROL, "Backspace"), "Control Backspace");
    assert_eq!(spoken(Modifiers::CONTROL, "Delete"), "Control Delete");
    assert_eq!(spoken(Modifiers::ALT, "Tab"), "Alt Tab");
    assert_eq!(spoken(CMD_SHIFT, "R"), "Shift Super R");
    assert_eq!(spoken(Modifiers::NONE, "ArrowUp"), "Up Arrow");
}

#[test]
fn spoken_text_and_caps_of_nothing_held_are_empty() {
    assert!(caps(Modifiers::NONE, None, Mac).is_empty());
    assert_eq!(spoken(Modifiers::NONE, None, Linux), "");
    assert_eq!(spoken(Modifiers::SHIFT, None, Mac), "Shift");
}

#[test]
fn cmd_or_ctrl_is_the_standard_modifier_of_each_system() {
    assert_eq!(Modifiers::cmd_or_ctrl(Mac), Modifiers::COMMAND);
    assert_eq!(Modifiers::cmd_or_ctrl(Linux), Modifiers::CONTROL);
}

// ----- the system the keys are bound for -----

#[gpui::test]
fn the_key_system_is_the_bound_one_else_the_host(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(key_system(cx), host_os());
        cx.set_global(KeySystem(Mac));
        assert_eq!(key_system(cx), Mac);
        cx.set_global(KeySystem(Linux));
        assert_eq!(key_system(cx), Linux);
    });
}

// ----- GPUI keystrokes -----

#[test]
fn keystrokes_name_modifiers_in_gpui_order() {
    let keystroke = |modifiers, name| Combo::new(modifiers, key(name)).keystroke();
    assert_eq!(
        keystroke(Modifiers::NONE, "Enter").as_deref(),
        Some("enter")
    );
    assert_eq!(
        keystroke(Modifiers::COMMAND, "Enter").as_deref(),
        Some("cmd-enter")
    );
    assert_eq!(keystroke(CMD_SHIFT, "R").as_deref(), Some("shift-cmd-r"));
    assert_eq!(
        keystroke(Modifiers::COMMAND, "Comma").as_deref(),
        Some("cmd-,")
    );
    assert_eq!(keystroke(Modifiers::NONE, "ArrowUp").as_deref(), Some("up"));
    assert_eq!(
        keystroke(Modifiers::NONE, "PageUp").as_deref(),
        Some("pageup")
    );
    assert_eq!(keystroke(Modifiers::NONE, "Numpad0"), None);
}

#[test]
fn every_captured_key_has_a_cap_a_spoken_name_and_a_keystroke_gpui_parses() {
    for name in KEY_NAMES {
        let combo = Combo::new(Modifiers::COMMAND, key(name));
        assert!(!combo.caps(Mac).is_empty(), "{name}");
        assert!(!combo.spoken(Mac).is_empty(), "{name}");
        assert!(!combo.spoken(Linux).is_empty(), "{name}");
        match combo.keystroke() {
            Some(keystroke) => {
                let parsed = gpui::Keystroke::parse_with_os(&keystroke, host_os())
                    .unwrap_or_else(|error| panic!("{keystroke} does not parse: {error}"));
                assert!(parsed.modifiers.platform, "{keystroke}");
                assert_eq!(
                    Some(parsed.key),
                    key(name).gpui_name(),
                    "{keystroke} keeps the key apart from its modifiers"
                );
            }
            None => assert!(name.starts_with("Numpad"), "{name} has no keystroke"),
        }
    }
}

// =========================================================
// The operating system and the bindings made at run time
// =========================================================

#[gpui::test]
fn the_host_os_is_the_one_gpui_reports(cx: &mut TestAppContext) {
    // GPUI resolves `KeyBinding::load` against its own answer, while
    // `unparse` and `display` take ours, so the two must agree.
    cx.update(|cx| assert_eq!(cx.platform_info().os, host_os()));
}

#[gpui::test]
fn a_runtime_binding_holds_the_keystroke_of_its_combo(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for name in KEY_NAMES {
            let Some(keystroke) = Combo::new(CMD_SHIFT, key(name)).keystroke() else {
                continue;
            };
            let binding = runtime_binding(&keystroke, gpui::NoAction, None, cx);
            let parsed = gpui::Keystroke::parse_with_os(&keystroke, host_os()).expect("parses");
            assert_eq!(binding.keystrokes()[0].inner(), &parsed, "{keystroke}");
        }
    });
}

#[gpui::test]
fn a_runtime_binding_matches_the_keystroke_a_user_types(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let binding = runtime_binding("cmd-shift-k", gpui::NoAction, None, cx);
        let typed = gpui::Keystroke::parse_with_os("cmd-shift-k", host_os()).expect("parses");
        let other = gpui::Keystroke::parse_with_os("cmd-k", host_os()).expect("parses");
        assert_eq!(binding.match_keystrokes(&[typed]), Some(false));
        assert_eq!(binding.match_keystrokes(&[other]), None);
    });
}

#[gpui::test]
fn a_runtime_binding_carries_its_context(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let binding = runtime_binding("enter", gpui::NoAction, Some("Launcher && !Modal"), cx);
        let predicate = binding.predicate().expect("a context was given");
        assert_eq!(predicate.to_string(), "Launcher && !Modal");
        assert!(
            runtime_binding("enter", gpui::NoAction, None, cx)
                .predicate()
                .is_none()
        );
    });
}

#[test]
fn a_keystroke_unparsed_for_the_host_parses_back_to_itself() {
    for name in KEY_NAMES {
        let Some(keystroke) = Combo::new(CMD_SHIFT, key(name)).keystroke() else {
            continue;
        };
        let parsed = gpui::Keystroke::parse_with_os(&keystroke, host_os()).expect("parses");
        let written = parsed.unparse(host_os());
        let again = gpui::Keystroke::parse_with_os(&written, host_os())
            .unwrap_or_else(|error| panic!("{written} does not parse: {error}"));
        assert_eq!(again, parsed, "{keystroke} written as {written}");
    }
}
