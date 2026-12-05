// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn request(settings_key: &str, label: &str, combo: Option<&str>) -> ShortcutRequest<&'static str> {
    ShortcutRequest {
        settings_key: settings_key.to_string(),
        label: label.to_string(),
        combo: combo.map(str::to_string),
        target: "target",
    }
}

fn launcher(combo: Option<&str>) -> ShortcutRequest<&'static str> {
    request(LAUNCHER_SETTINGS_KEY, "Global Shortcut", combo)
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
            "gadgets.clipboard-manager.shortcut.open-clipboard",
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
            LAUNCHER_SETTINGS_KEY,
            "gadgets.clipboard-manager.shortcut.open-clipboard",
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
        plan.problems.get(LAUNCHER_SETTINGS_KEY),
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
        plan.problems.get(LAUNCHER_SETTINGS_KEY),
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

    assert_eq!(accepted_keys(&plan), vec![LAUNCHER_SETTINGS_KEY]);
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
        vec![LAUNCHER_SETTINGS_KEY, "gadgets.notes.shortcut.new"]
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

    assert_eq!(accepted_keys(&plan), vec![LAUNCHER_SETTINGS_KEY]);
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
fn a_rejection_serializes_the_whole_chain_as_its_reason() {
    use anyhow::Context as _;

    let error = Err::<(), _>(std::io::Error::other("HotKey already registered"))
        .context("register Alt+Space")
        .expect_err("fails");
    let problem = ShortcutProblem::Rejected {
        error: SharedError::from(error),
    };

    assert_eq!(
        serde_json::to_value(&problem).expect("serializes"),
        serde_json::json!({
            "kind": "rejected",
            "reason": "register Alt+Space: HotKey already registered"
        })
    );
}

#[test]
fn problems_serialize_with_a_kind_tag() {
    let cases = [
        (
            ShortcutProblem::Missing,
            serde_json::json!({ "kind": "missing" }),
        ),
        (
            ShortcutProblem::Invalid {
                combo: "Shift+NotAKey".into(),
            },
            serde_json::json!({ "kind": "invalid", "combo": "Shift+NotAKey" }),
        ),
        (
            ShortcutProblem::TakenBy {
                label: "New Note".into(),
            },
            serde_json::json!({ "kind": "takenBy", "label": "New Note" }),
        ),
        (
            ShortcutProblem::Rejected {
                error: SharedError::msg("HotKey already registered"),
            },
            serde_json::json!({ "kind": "rejected", "reason": "HotKey already registered" }),
        ),
    ];
    for (problem, expected) in cases {
        assert_eq!(
            serde_json::to_value(&problem).expect("serializes"),
            expected
        );
    }
}

#[test]
fn the_problem_store_hands_out_the_latest_problems() {
    let store = ShortcutProblems::default();
    assert!(store.snapshot().is_empty());

    store.replace(BTreeMap::from([(
        LAUNCHER_SETTINGS_KEY.to_string(),
        ShortcutProblem::Missing,
    )]));
    assert_eq!(
        store.snapshot().get(LAUNCHER_SETTINGS_KEY),
        Some(&ShortcutProblem::Missing)
    );

    store.replace(BTreeMap::new());
    assert!(store.snapshot().is_empty());
}
