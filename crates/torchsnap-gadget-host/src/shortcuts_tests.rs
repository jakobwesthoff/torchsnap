// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use global_hotkey::hotkey::HotKey as Shortcut;
use torchsnap_base::settings::keys::GlobalShortcut;

fn request(settings_key: &str, label: &str, combo: Option<&str>) -> ShortcutRequest<&'static str> {
    ShortcutRequest {
        settings_key: settings_key.to_string(),
        label: label.to_string(),
        combo: combo.map(str::to_string),
        target: "target",
    }
}

fn launcher(combo: Option<&str>) -> ShortcutRequest<&'static str> {
    request(GlobalShortcut::KEY, "Global Shortcut", combo)
}

fn accepted_keys<T>(plan: &ShortcutPlan<T>) -> Vec<&str> {
    plan.accepted
        .iter()
        .map(|(_, r)| r.settings_key.as_str())
        .collect()
}

#[test]
fn valid_distinct_shortcuts_are_all_accepted_in_order() {
    let plan = plan_shortcuts(vec![
        launcher(Some("CommandOrControl+Shift+Space")),
        request(
            "gadgets.app-torchsnap-clipboard-manager.shortcut.open-clipboard",
            "Open Clipboard History",
            Some("Shift+Super+V"),
        ),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Alt+N"),
        ),
    ]);

    assert_eq!(
        accepted_keys(&plan),
        vec![
            GlobalShortcut::KEY,
            "gadgets.app-torchsnap-clipboard-manager.shortcut.open-clipboard",
            "gadgets.notes.shortcut.new",
        ]
    );
    assert!(plan.problems.is_empty());
    assert_eq!(
        plan.accepted[2].0,
        "Control+Alt+N".parse::<Shortcut>().expect("parses")
    );
}

#[test]
fn a_missing_launcher_shortcut_is_skipped_and_reported() {
    let plan = plan_shortcuts(vec![
        launcher(None),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Alt+N"),
        ),
    ]);

    assert_eq!(accepted_keys(&plan), vec!["gadgets.notes.shortcut.new"]);
    assert_eq!(
        plan.problems.get(GlobalShortcut::KEY),
        Some(&ShortcutProblem::Missing)
    );
}

#[test]
fn an_invalid_shortcut_is_skipped_and_the_others_still_register() {
    let plan = plan_shortcuts(vec![
        launcher(Some("Shift+NotAKey")),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Alt+N"),
        ),
        request("gadgets.todo.shortcut.add", "Add Todo", Some("Control++")),
    ]);

    assert_eq!(accepted_keys(&plan), vec!["gadgets.notes.shortcut.new"]);
    assert_eq!(
        plan.problems.get(GlobalShortcut::KEY),
        Some(&ShortcutProblem::Invalid {
            combo: "Shift+NotAKey".to_string()
        })
    );
    assert_eq!(
        plan.problems.get("gadgets.todo.shortcut.add"),
        Some(&ShortcutProblem::Invalid {
            combo: "Control++".to_string()
        })
    );
}

#[test]
fn the_launcher_keeps_a_combo_a_gadget_repeats() {
    let plan = plan_shortcuts(vec![
        launcher(Some("Control+Space")),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Space"),
        ),
    ]);

    assert_eq!(accepted_keys(&plan), vec![GlobalShortcut::KEY]);
    assert_eq!(
        plan.problems.get("gadgets.notes.shortcut.new"),
        Some(&ShortcutProblem::TakenBy {
            label: "Global Shortcut".to_string()
        })
    );
}

#[test]
fn the_first_gadget_keeps_a_combo_a_later_gadget_repeats() {
    let plan = plan_shortcuts(vec![
        launcher(Some("Control+Space")),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Alt+N"),
        ),
        request(
            "gadgets.news.shortcut.open",
            "Open News",
            Some("Control+Alt+N"),
        ),
    ]);

    assert_eq!(
        accepted_keys(&plan),
        vec![GlobalShortcut::KEY, "gadgets.notes.shortcut.new"]
    );
    assert_eq!(
        plan.problems.get("gadgets.news.shortcut.open"),
        Some(&ShortcutProblem::TakenBy {
            label: "New Note".to_string()
        })
    );
}

// Duplicates are found on the parsed shortcut, so different
// spellings of one combo still collide.
#[test]
fn different_spellings_of_one_combo_collide() {
    let plan = plan_shortcuts(vec![
        launcher(Some("Control+Alt+K")),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("alt+ctrl+KeyK"),
        ),
    ]);

    assert_eq!(accepted_keys(&plan), vec![GlobalShortcut::KEY]);
    assert!(matches!(
        plan.problems.get("gadgets.notes.shortcut.new"),
        Some(ShortcutProblem::TakenBy { .. })
    ));
}

// A shortcut that was skipped keeps no combo, so a later request
// with the same combo takes it.
#[test]
fn a_combo_left_by_a_skipped_shortcut_is_free() {
    let plan = plan_shortcuts(vec![
        launcher(None),
        request(
            "gadgets.notes.shortcut.new",
            "New Note",
            Some("Control+Space"),
        ),
    ]);

    assert_eq!(accepted_keys(&plan), vec!["gadgets.notes.shortcut.new"]);
}

#[test]
fn the_problem_store_hands_out_the_latest_problems() {
    let store = ShortcutProblems::default();
    assert!(store.snapshot().is_empty());

    store.replace(BTreeMap::from([(
        GlobalShortcut::KEY.to_string(),
        ShortcutProblem::Missing,
    )]));
    assert_eq!(
        store.snapshot().get(GlobalShortcut::KEY),
        Some(&ShortcutProblem::Missing)
    );

    store.replace(BTreeMap::new());
    assert!(store.snapshot().is_empty());
}

#[test]
fn the_subscribers_of_the_problem_store_wake_only_when_the_problems_differ() {
    let store = ShortcutProblems::default();
    let mut problems = store.subscribe();
    let missing = BTreeMap::from([(GlobalShortcut::KEY.to_string(), ShortcutProblem::Missing)]);

    store.replace(BTreeMap::new());
    assert!(!problems.has_changed().expect("the store lives"));
    store.replace(missing.clone());
    assert!(problems.has_changed().expect("the store lives"));
    assert_eq!(*problems.borrow_and_update(), missing);
    store.replace(missing);
    assert!(!problems.has_changed().expect("the store lives"));
}

// -------------------------------------------------------
// Recorder accelerators
//
// The shortcut recorder writes these accelerator strings to
// the settings store and `register_all_shortcuts` parses
// them into `Shortcut`s. Shortcut planning finds collisions
// by comparing parsed shortcuts with `==`, so every combo the
// recorder can produce must parse, and combos that differ
// only in a modifier must stay distinct.
// -------------------------------------------------------

/// Non-modifier keys as the shortcut recorder spells them in an accelerator:
/// `A`, not `KeyA`.
const RECORDER_KEYS: &[&str] = &[
    "A",
    "K",
    "Z",
    "0",
    "5",
    "9",
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Backquote",
    "Comma",
    "Period",
    "Slash",
    "F1",
    "F12",
    "F13",
    "F24",
];

/// Modifier tokens in the order the shortcut recorder writes them.
fn recorder_modifiers() -> [(&'static str, global_hotkey::hotkey::Modifiers); 4] {
    use global_hotkey::hotkey::Modifiers;
    [
        ("Control", Modifiers::CONTROL),
        ("Alt", Modifiers::ALT),
        ("Shift", Modifiers::SHIFT),
        ("Super", Modifiers::META),
    ]
}

#[test]
fn every_modifier_combination_the_recorder_writes_parses_into_a_distinct_shortcut() {
    use global_hotkey::hotkey::Modifiers;

    let modifiers = recorder_modifiers();
    let mut parsed: Vec<(String, Shortcut)> = Vec::new();

    // Each bit of `mask` picks one modifier, so 0..16 covers every
    // subset from no modifier to all four.
    for mask in 0u8..16 {
        let chosen: Vec<_> = modifiers
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, modifier)| *modifier)
            .collect();
        let expected_mods = chosen
            .iter()
            .fold(Modifiers::empty(), |acc, (_, flag)| acc | *flag);

        for key in RECORDER_KEYS {
            let accelerator = chosen
                .iter()
                .map(|(token, _)| *token)
                .chain(std::iter::once(*key))
                .collect::<Vec<_>>()
                .join("+");
            let shortcut = accelerator
                .parse::<Shortcut>()
                .unwrap_or_else(|e| panic!("{accelerator} should parse: {e}"));
            assert_eq!(shortcut.mods, expected_mods, "modifiers of {accelerator}");
            parsed.push((accelerator, shortcut));
        }
    }

    for (i, (a_name, a)) in parsed.iter().enumerate() {
        for (b_name, b) in parsed.iter().skip(i + 1) {
            assert_ne!(a, b, "{a_name} and {b_name} must be different shortcuts");
        }
    }
}

#[test]
fn ctrl_and_cmd_stay_different_shortcuts() {
    let ctrl = "Control+K".parse::<Shortcut>().expect("Control+K parses");
    let cmd = "Super+K".parse::<Shortcut>().expect("Super+K parses");
    assert_ne!(ctrl, cmd);
}

// Shortcuts saved before the recorder wrote `Super` and `Control`
// use `CommandOrControl`, which keeps meaning Cmd on macOS.
#[cfg(target_os = "macos")]
#[test]
fn saved_command_or_control_shortcuts_still_mean_cmd_on_macos() {
    let saved = "CommandOrControl+Shift+Space"
        .parse::<Shortcut>()
        .expect("the saved accelerator parses");
    let recorded = "Shift+Super+Space"
        .parse::<Shortcut>()
        .expect("the recorded accelerator parses");
    assert_eq!(saved, recorded);
}

#[test]
fn every_function_key_the_recorder_accepts_parses() {
    for n in 1..=24 {
        let accelerator = format!("F{n}");
        assert!(
            accelerator.parse::<Shortcut>().is_ok(),
            "{accelerator} should parse"
        );
    }
}
