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

mod through_a_host {
    use crate::GadgetHost;
    use crate::shortcuts::{LAUNCHER_SHORTCUT_LABEL, run_shortcut_reactor};
    use crate::test_support::host_fixture::*;
    use std::sync::{Arc, Mutex};
    use tokio::sync::mpsc;
    use torchsnap_base::console::Collector;
    use torchsnap_base::settings::keys::GlobalShortcut;
    use torchsnap_base::settings::keys::SettingKey as _;
    use torchsnap_gadget_manifest::test_support::gid;
    use torchsnap_gadget_services::host_api::commands::types::{ActionOutcome, Effect};
    use torchsnap_gadget_services::host_api::host::testing::{
        RecordingHost, RegisterBehaviour, RegisterScript,
    };
    use torchsnap_gadget_services::host_api::shortcuts::ShortcutProblem;

    #[test]
    fn a_shortcut_press_asks_the_host_for_its_stamp_and_hands_it_to_the_gadget() {
        let (fixture, seen, _sink) = stamp_fixture();
        *fixture.services.stamp.lock().expect("not poisoned") =
            Some(stamp_of(9, std::time::Duration::ZERO));
        fixture.host.register_all_shortcuts();

        press(&fixture.services, "gadgets.stamper.openShortcut");

        assert_eq!(
            *seen.lock().expect("not poisoned"),
            ["shortcut open Some(9)"]
        );
    }

    // =========================================================
    // Shortcut registration
    // =========================================================

    fn registered_keys(services: &RecordingHost) -> Vec<String> {
        services
            .registrations
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(key, _)| key.clone())
            .collect()
    }

    #[test]
    fn the_launcher_and_active_gadget_shortcuts_are_registered_and_announced() {
        let mut fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(None),
        }));

        fixture.host.register_all_shortcuts();

        assert_eq!(
            registered_keys(&fixture.services),
            vec!["global_shortcut", "gadgets.things.openShortcut"]
        );
        assert!(fixture.services.calls().is_empty());
        assert!(fixture.host.shortcut_problems().is_empty());
    }

    #[test]
    fn a_gadget_that_is_switched_off_registers_no_shortcut() {
        let mut fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(None),
        }));
        fixture.host.slots[0].mark_enabled(false);

        fixture.host.register_all_shortcuts();

        assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
    }

    #[test]
    fn pressing_the_launcher_shortcut_calls_the_launcher_hook() {
        let fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        fixture.host.register_all_shortcuts();

        press(&fixture.services, GlobalShortcut::KEY);

        assert!(
            fixture
                .services
                .calls()
                .contains(&"on_launcher_shortcut".to_string())
        );
    }

    /// Press the shortcut of a gadget that answers with `outcome`.
    /// Returns the calls the host services saw and the records written.
    fn press_shortcut_answering(
        outcome: ActionOutcome,
    ) -> (Vec<String>, Vec<Arc<torchsnap_base::console::Record>>) {
        let (calls, records, _fixture) = press_shortcut_answering_in(outcome);
        (calls, records)
    }

    #[test]
    fn a_gadget_shortcut_that_asks_for_a_view_shows_the_launcher_on_it() {
        let (calls, records) = press_shortcut_answering(outcome_of(vec![open_view("main")]));

        assert!(
            calls.contains(&"show_view things main None None".to_string()),
            "{calls:?}"
        );
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_shortcuts_view_keeps_the_argument_and_the_query_it_asked_for() {
        let request = Effect::OpenView(
            torchsnap_gadget_services::host_api::commands::types::ViewRequest::named("main")
                .argument("h7")
                .query("2+"),
        );
        let (calls, _) = press_shortcut_answering(outcome_of(vec![request]));

        assert!(
            calls.contains(&r#"show_view things main Some("h7") Some("2+")"#.to_string()),
            "{calls:?}"
        );
    }

    #[test]
    fn a_gadget_shortcut_without_effects_leaves_the_launcher_alone() {
        let (calls, records) = press_shortcut_answering(ActionOutcome::none());

        assert!(calls.is_empty(), "{calls:?}");
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    /// A host with one [`ShortcutGadget`], whose shortcut opens a view, and
    /// the console of that host.
    fn fixture_with_a_shortcut() -> (Fixture, Collector) {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(Some(outcome_of(vec![open_view("main")]))),
        }));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        (fixture, collector)
    }

    fn trigger_lines(collector: &Collector) -> Vec<Arc<torchsnap_base::console::Record>> {
        let mut records = collector.records();
        records.retain(|record| record.target == "shortcuts.trigger");
        records
    }

    #[test]
    fn a_shortcut_triggered_by_name_does_what_its_key_press_does() {
        let (fixture, collector) = fixture_with_a_shortcut();

        fixture.host.trigger_shortcut("things", "open");

        assert_eq!(
            fixture.services.calls(),
            ["show_view things main None None"]
        );
        assert!(trigger_lines(&collector).is_empty());
    }

    #[test]
    fn a_name_no_active_gadget_has_is_reported_once_and_does_nothing() {
        let unknown = |gadget: &str, shortcut: &str, active: bool| {
            let (fixture, collector) = fixture_with_a_shortcut();
            fixture.host.slots[0].mark_enabled(active);
            fixture.host.trigger_shortcut(gadget, shortcut);
            assert!(fixture.services.calls().is_empty());
            let records = trigger_lines(&collector);
            assert_eq!(records.len(), 1, "{records:#?}");
            assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
            records[0].message.clone()
        };

        assert_eq!(
            unknown("others", "open", true),
            r#"Found nothing to trigger: no active gadget "others" has a shortcut "open""#
        );
        assert_eq!(
            unknown("things", "close", true),
            r#"Found nothing to trigger: no active gadget "things" has a shortcut "close""#
        );
        assert_eq!(
            unknown("things", "open", false),
            r#"Found nothing to trigger: no active gadget "things" has a shortcut "open""#
        );
    }

    #[test]
    fn a_gadget_shortcut_opens_the_settings_section_of_its_gadget() {
        let (calls, records) = press_shortcut_answering(ActionOutcome::open_settings());

        assert_eq!(calls, ["show_settings Some(\"things\")"]);
        assert_eq!(records.len(), 0, "{records:#?}");
    }

    #[test]
    fn a_gadget_shortcut_drops_the_effects_that_need_a_launcher_with_one_warn_each() {
        for effect in [
            Effect::Dismiss,
            Effect::CloseView,
            Effect::SetQuery("q".into()),
            Effect::Select("k".into()),
            Effect::Extension {
                kind: "x".into(),
                args: Vec::new(),
            },
        ] {
            let name = effect.name();
            let (calls, records) = press_shortcut_answering(outcome_of(vec![effect]));

            assert!(calls.is_empty(), "{name}: {calls:?}");
            assert_eq!(records.len(), 1, "{name}: {records:#?}");
            assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
            assert_eq!(records[0].gadget.as_deref(), Some("things"));
            assert!(
                records[0].message.contains(name) && records[0].message.contains("shortcut"),
                "{}",
                records[0].message
            );
        }
    }

    #[test]
    fn a_thousand_repeats_of_a_dropped_effect_write_one_warn_with_the_count() {
        let (calls, records) = press_shortcut_answering(outcome_of(vec![Effect::CloseView; 1_000]));

        assert!(calls.is_empty(), "{calls:?}");
        assert_eq!(records.len(), 1, "{} records", records.len());
        assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
        assert!(
            records[0].message.contains("1000") && records[0].message.contains("close"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn different_dropped_effects_write_one_warn_each_in_the_order_they_came() {
        let (_, records) = press_shortcut_answering(outcome_of(vec![
            Effect::CloseView,
            Effect::SetQuery("a".into()),
            Effect::CloseView,
            Effect::SetQuery("b".into()),
            Effect::CloseView,
        ]));

        assert_eq!(records.len(), 2, "{records:#?}");
        assert!(records[0].message.contains("3") && records[0].message.contains("close"));
        assert!(
            records[1].message.contains("2") && records[1].message.contains("set-query"),
            "{}",
            records[1].message
        );
    }

    #[test]
    fn a_shortcut_that_asks_for_several_views_opens_the_first_and_records_the_others() {
        let (calls, records) = press_shortcut_answering(outcome_of(vec![
            open_view("main"),
            open_view("second"),
            open_view("third"),
        ]));

        assert_eq!(calls, ["show_view things main None None"]);
        assert_eq!(records.len(), 1, "{records:#?}");
        assert!(
            records[0].message.contains("open-view")
                && records[0].message.contains("2 in all")
                && records[0].message.contains("a shortcut"),
            "{}",
            records[0].message
        );
    }

    /// The records under `gadget.shortcut` after the press of a shortcut
    /// whose gadget answers `on_press`, or an error for `None`.
    fn failures_of_pressing(
        on_press: Option<ActionOutcome>,
    ) -> Vec<Arc<torchsnap_base::console::Record>> {
        let mut fixture = fixture();
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(on_press),
        }));
        let collector = Collector::new(true);
        fixture.host.set_console(collector.log());
        fixture.host.register_all_shortcuts();

        press(&fixture.services, "gadgets.things.openShortcut");

        assert!(fixture.services.calls().is_empty());
        let mut records = collector.records();
        records.retain(|record| record.target == "gadget.shortcut");
        records
    }

    #[test]
    fn a_shortcut_that_fails_writes_one_warning_with_its_id_and_the_reason() {
        let said = outcome_of(vec![Effect::ShowMessage("no network".into())]);
        for (on_press, reason) in [(Some(said), "no network"), (None, "no answer configured")] {
            let records = failures_of_pressing(on_press);

            assert_eq!(records.len(), 1, "{records:#?}");
            assert_eq!(records[0].level, torchsnap_base::console::Level::Warn);
            assert_eq!(records[0].gadget.as_deref(), Some("things"));
            assert_eq!(
                records[0].message,
                format!("Could not run the shortcut open: {reason}")
            );
        }
    }

    #[test]
    fn a_failing_gadget_shortcut_handler_does_not_reach_the_host() {
        let mut fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(None),
        }));
        fixture.host.register_all_shortcuts();

        press(&fixture.services, "gadgets.things.openShortcut");

        assert!(fixture.services.calls().is_empty());
    }

    #[test]
    fn a_combo_the_services_refuse_becomes_a_rejected_problem_for_its_key() {
        let mut fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("things"),
            on_press: Mutex::new(None),
        }));
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                "gadgets.things.openShortcut".to_string(),
                "held by another app".to_string(),
            );

        fixture.host.register_all_shortcuts();

        assert_eq!(registered_keys(&fixture.services), vec!["global_shortcut"]);
        assert!(matches!(
            fixture
                .host
                .shortcut_problems()
                .get("gadgets.things.openShortcut"),
            Some(ShortcutProblem::Rejected { error }) if error.to_string() == "held by another app"
        ));
    }

    #[test]
    fn a_missing_or_invalid_launcher_combo_is_a_problem_and_nothing_is_registered() {
        let fixture = fixture();

        fixture.host.register_all_shortcuts();
        assert_eq!(
            fixture.host.shortcut_problems().get(GlobalShortcut::KEY),
            Some(&ShortcutProblem::Missing)
        );

        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("NotAKey+++"));
        fixture.host.register_all_shortcuts();
        assert!(matches!(
            fixture.host.shortcut_problems().get(GlobalShortcut::KEY),
            Some(ShortcutProblem::Invalid { .. })
        ));
        assert!(registered_keys(&fixture.services).is_empty());
    }

    // =========================================================
    // Registration the host could not carry out, and the reactor
    // =========================================================

    /// A fixture with a launcher combo and one `ShortcutGadget` per id,
    /// each with its own combo, so no two collide.
    fn fixture_with_shortcuts(gadgets: &[(&'static str, &str)]) -> Fixture {
        let mut fixture = fixture();
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+Space"));
        for (id, combo) in gadgets {
            fixture.store.set(
                &format!("gadgets.{id}.openShortcut"),
                serde_json::json!(combo),
            );
            fixture.add_gadget(Arc::new(ShortcutGadget {
                id: gid(id),
                on_press: Mutex::new(None),
            }));
        }
        fixture
    }

    fn script(
        fixture: &Fixture,
        script: impl Fn(usize) -> RegisterBehaviour + Send + Sync + 'static,
    ) {
        let script: RegisterScript = Arc::new(script);
        *fixture
            .services
            .register_script
            .lock()
            .expect("not poisoned") = Some(script);
    }

    fn rejection(fixture: &Fixture, key: &str) -> Option<String> {
        match fixture.host.shortcut_problems().remove(key) {
            Some(ShortcutProblem::Rejected { error }) => Some(error.to_string()),
            _ => None,
        }
    }

    fn current_thread_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime builds")
    }

    /// The pieces of a reactor test: the host behind an `Arc`, and the channel the test owns, so that dropping the sender
    /// ends the loop.
    struct Reactor {
        host: Arc<GadgetHost>,
        signals: mpsc::Sender<()>,
        receiver: mpsc::Receiver<()>,
        /// The directory of the host's fixture, see [`TestHost`].
        _dir: tempfile::TempDir,
    }

    fn reactor_of(fixture: Fixture) -> (Reactor, Arc<RecordingHost>) {
        let (signals, receiver) = mpsc::channel(1);
        let recording = Arc::clone(&fixture.services);
        (
            Reactor {
                host: Arc::new(fixture.host),
                signals,
                receiver,
                _dir: fixture.dir,
            },
            recording,
        )
    }

    #[test]
    fn the_reactor_does_not_starve_other_tasks_while_registering() {
        let fixture = fixture_with_shortcuts(&[]);
        let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
        let entered = Mutex::new(Some(entered));
        let recorded = Arc::clone(&order);
        script(&fixture, move |_| {
            recorded.lock().expect("not poisoned").push("registering");
            if let Some(entered) = entered.lock().expect("not poisoned").take() {
                torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
            }
            // The bound is a safety net: a reactor that blocks its only
            // thread here makes the wait run out instead of hanging.
            let released = gate
                .lock()
                .expect("not poisoned")
                .recv_timeout(std::time::Duration::from_secs(2))
                .is_ok();
            recorded.lock().expect("not poisoned").push(if released {
                "released"
            } else {
                "timed out"
            });
            RegisterBehaviour::Apply
        });
        let reactor = reactor_of(fixture).0;

        // The reactor and this future share the runtime's one thread. The
        // registration itself runs where `torchsnap_base::runtime::spawn_blocking`
        // puts it, on the process-wide runtime's pool.
        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
            reactor.signals.send(()).await.expect("the reactor listens");
            entered_receiver.await.expect("the registration started");
            order.lock().expect("not poisoned").push("other ran");
            release.send(()).expect("the registration waits");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            *order.lock().expect("not poisoned"),
            vec!["registering", "other ran", "released"]
        );
    }

    #[test]
    fn an_unanswered_registration_keeps_what_did_not_change() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA"), ("b", "Alt+KeyB")]);
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                "gadgets.a.openShortcut".to_string(),
                "held by another app".to_string(),
            );
        script(&fixture, |call| match call {
            0 => RegisterBehaviour::Apply,
            _ => RegisterBehaviour::Unanswered { applied: false },
        });
        fixture.host.register_all_shortcuts();
        assert_eq!(
            rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
            Some("held by another app")
        );

        // The launcher combo changes and a gadget with a combo of its own
        // appears, then the host does not answer.
        fixture
            .store
            .set(GlobalShortcut::KEY, serde_json::json!("Alt+KeyL"));
        let mut fixture = fixture;
        fixture
            .store
            .set("gadgets.c.openShortcut", serde_json::json!("Alt+KeyC"));
        fixture.add_gadget(Arc::new(ShortcutGadget {
            id: gid("c"),
            on_press: Mutex::new(None),
        }));
        fixture.host.register_all_shortcuts();

        assert_eq!(
            rejection(&fixture, "gadgets.a.openShortcut").as_deref(),
            Some("held by another app"),
            "an unchanged key keeps the state it had"
        );
        assert_eq!(
            rejection(&fixture, "gadgets.b.openShortcut"),
            None,
            "an unchanged key that worked still does"
        );
        for changed in [GlobalShortcut::KEY, "gadgets.c.openShortcut"] {
            assert_eq!(
                rejection(&fixture, changed).as_deref(),
                Some("the app did not answer in time"),
                "{changed} was not registered"
            );
        }
        assert!(fixture.services.calls().is_empty());
    }

    #[test]
    fn a_planning_problem_survives_an_unanswered_registration() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+Space")]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });

        fixture.host.register_all_shortcuts();

        assert_eq!(
            fixture
                .host
                .shortcut_problems()
                .get("gadgets.a.openShortcut"),
            Some(&ShortcutProblem::TakenBy {
                label: LAUNCHER_SHORTCUT_LABEL.to_string()
            })
        );
    }

    #[test]
    fn a_first_registration_that_is_not_answered_marks_every_requested_key() {
        let fixture = fixture_with_shortcuts(&[("a", "Alt+KeyA")]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });

        fixture.host.register_all_shortcuts();

        for key in [GlobalShortcut::KEY, "gadgets.a.openShortcut"] {
            assert_eq!(
                rejection(&fixture, key).as_deref(),
                Some("the app did not answer in time"),
                "{key}"
            );
        }
        assert_eq!(fixture.host.shortcut_problems().len(), 2);
    }

    #[test]
    fn the_reactor_tries_once_more_after_an_unanswered_registration() {
        let fixture = fixture_with_shortcuts(&[]);
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .insert(
                GlobalShortcut::KEY.to_string(),
                "held by another app".to_string(),
            );
        script(&fixture, |call| match call {
            1 => RegisterBehaviour::Unanswered { applied: true },
            _ => RegisterBehaviour::Apply,
        });
        fixture.host.register_all_shortcuts();
        assert!(rejection(&fixture, GlobalShortcut::KEY).is_some());
        // The OS lets go of the combo, and the next registration does not
        // answer in time although it registered.
        fixture
            .services
            .refuse
            .lock()
            .expect("not poisoned")
            .clear();
        let (reactor, services) = reactor_of(fixture);
        let host = Arc::clone(&reactor.host);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert!(host.shortcut_problems().is_empty(), "the retry settled it");
        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            3
        );
        assert_eq!(
            services
                .registrations
                .lock()
                .expect("not poisoned")
                .iter()
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>(),
            vec![GlobalShortcut::KEY]
        );
    }

    #[test]
    fn the_reactor_does_not_retry_a_retry() {
        let fixture = fixture_with_shortcuts(&[]);
        script(&fixture, |_| RegisterBehaviour::Unanswered {
            applied: false,
        });
        let (reactor, services) = reactor_of(fixture);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2,
            "one round and one retry"
        );
    }

    #[test]
    fn the_reactor_survives_a_registration_that_panics() {
        let fixture = fixture_with_shortcuts(&[]);
        let (entered, entered_receiver) = tokio::sync::oneshot::channel::<()>();
        let entered = Mutex::new(Some(entered));
        script(&fixture, move |call| {
            if call == 0 {
                if let Some(entered) = entered.lock().expect("not poisoned").take() {
                    torchsnap_base::best_effort::discard(entered.send(()), "the test waits for it");
                }
                return RegisterBehaviour::Panic;
            }
            RegisterBehaviour::Apply
        });
        let (reactor, services) = reactor_of(fixture);

        current_thread_runtime().block_on(async {
            let task = tokio::spawn(run_shortcut_reactor(reactor.host, reactor.receiver));
            reactor.signals.send(()).await.expect("the reactor listens");
            // The second signal comes while the first registration runs,
            // after the loop drained its queue, so it is a round of its own.
            entered_receiver.await.expect("the registration started");
            reactor.signals.send(()).await.expect("the reactor listens");
            drop(reactor.signals);
            task.await.expect("the reactor ended");
        });

        assert_eq!(
            services
                .register_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            2
        );
        assert_eq!(
            services.registrations.lock().expect("not poisoned").len(),
            1
        );
    }
}
