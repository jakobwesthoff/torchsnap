// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_base::console::testing::collecting_console;
use torchsnap_base::console::{Level, Value};
use torchsnap_gadget_ui::ViewRequest;

fn every_effect() -> Vec<Effect> {
    vec![
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("calendar")),
        Effect::OpenSettings,
        Effect::ShowMessage("done".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("row".into()),
        Effect::RerunQuery,
        Effect::ReportProblem("lost".into()),
        Effect::ClearProblem,
        Effect::Extension {
            kind: "x".into(),
            args: vec![],
        },
    ]
}

#[test]
fn without_a_stamp_only_the_gadget_wide_effects_count() {
    let judged = judge_background(false, every_effect());
    assert_eq!(
        judged.honoured,
        vec![
            Effect::RerunQuery,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem
        ]
    );
    let names: Vec<_> = judged.dropped.names().collect();
    assert_eq!(
        names,
        [
            "dismiss",
            "close-view",
            "open-view",
            "open-settings",
            "show-message",
            "set-query",
            "select",
            "extension"
        ]
    );
}

#[test]
fn with_a_stamp_dismiss_and_show_message_count_too() {
    let judged = judge_background(true, every_effect());
    assert_eq!(
        judged.honoured,
        vec![
            Effect::Dismiss,
            Effect::ShowMessage("done".into()),
            Effect::RerunQuery,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem,
        ]
    );
    let names: Vec<_> = judged.dropped.names().collect();
    assert_eq!(
        names,
        [
            "close-view",
            "open-view",
            "open-settings",
            "set-query",
            "select",
            "extension"
        ]
    );
}

#[test]
fn a_settings_action_takes_the_first_message_and_the_gadget_wide_effects() {
    let judged = judge_settings_action(every_effect());

    assert_eq!(judged.message.as_deref(), Some("done"));
    assert_eq!(
        judged.honoured,
        vec![
            Effect::RerunQuery,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem
        ]
    );
    let names: Vec<_> = judged.dropped.names().collect();
    assert_eq!(
        names,
        [
            "dismiss",
            "close-view",
            "open-view",
            "set-query",
            "select",
            "extension"
        ],
        "open-settings has nothing to open on a settings page and is not reported"
    );
}

#[test]
fn a_second_message_of_a_settings_action_is_dropped_and_counted() {
    let judged = judge_settings_action(vec![
        Effect::ShowMessage("first".into()),
        Effect::ShowMessage("second".into()),
        Effect::ShowMessage("third".into()),
    ]);

    assert_eq!(judged.message.as_deref(), Some("first"));
    assert!(judged.honoured.is_empty());
    assert_eq!(judged.dropped, Dropped(vec![("show-message", 2)]));
}

#[test]
fn a_settings_action_with_no_effects_gives_an_empty_verdict() {
    assert_eq!(judge_settings_action(Vec::new()), JudgedAction::default());
}

#[test]
fn dropped_effects_of_one_kind_are_counted_once_each() {
    let judged = judge_background(
        false,
        vec![Effect::Dismiss, Effect::RerunQuery, Effect::Dismiss],
    );
    assert_eq!(judged.honoured, vec![Effect::RerunQuery]);
    assert_eq!(judged.dropped, Dropped(vec![("dismiss", 2)]));
}

#[test]
fn no_effects_give_an_empty_verdict() {
    assert_eq!(judge_background(true, vec![]), Judged::default());
}

fn kind(entry: UpdateEntry, stamped: bool, answers_input: bool) -> CallKind {
    CallKind {
        surface: torchsnap_gadget_ui::Surface::Launcher,
        entry,
        stamped,
        answers_input,
        refused: false,
    }
}

/// Every effect a view can return, one of each.
fn every_view_effect() -> Vec<Effect> {
    vec![
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("entry")),
        Effect::OpenSettings,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::RerunQuery,
        Effect::ReportProblem("p".into()),
        Effect::ClearProblem,
    ]
}

fn names(effects: &[Effect]) -> Vec<&'static str> {
    effects.iter().map(Effect::name).collect()
}

#[test]
fn each_call_kind_honours_its_row_of_the_effects_matrix() {
    let ui = |kind: CallKind| names(&judge_view_effects(kind, every_view_effect()).ui);
    let all_ui = [
        "dismiss",
        "close-view",
        "open-view",
        "open-settings",
        "show-message",
        "set-query",
        "select",
    ];
    assert_eq!(ui(kind(UpdateEntry::OpenUser, true, true)), all_ui);
    assert_eq!(
        ui(kind(UpdateEntry::OpenUser, false, false)),
        ["show-message"],
        "an open without the user's stamp is held to a rebuild's row"
    );
    assert_eq!(
        ui(kind(UpdateEntry::Rebuild, false, false)),
        ["show-message"]
    );
    assert_eq!(ui(kind(UpdateEntry::Update, true, true)), all_ui);
    assert_eq!(
        ui(kind(UpdateEntry::Update, true, false)),
        [
            "dismiss",
            "close-view",
            "open-view",
            "show-message",
            "set-query",
            "select"
        ],
        "open-settings needs an answer to what the user typed or ran"
    );
    assert_eq!(
        ui(kind(UpdateEntry::Update, false, false)),
        ["close-view", "show-message"]
    );
}

#[test]
fn gadget_wide_effects_pass_from_every_call() {
    for entry in [
        UpdateEntry::OpenUser,
        UpdateEntry::Rebuild,
        UpdateEntry::Update,
    ] {
        for stamped in [false, true] {
            let judged = judge_view_effects(kind(entry, stamped, false), every_view_effect());
            assert_eq!(
                names(&judged.gadget),
                ["rerun-query", "report-problem", "clear-problem"],
                "{entry:?} {stamped}"
            );
        }
    }
}

/// The drops of a call that asked for one effect of each of `names`.
fn one_of_each(names: &[&'static str]) -> Dropped {
    Dropped(names.iter().map(|name| (*name, 1)).collect())
}

#[test]
fn what_a_call_may_not_ask_for_is_dropped_by_name() {
    let judged = judge_view_effects(
        kind(UpdateEntry::Rebuild, false, false),
        every_view_effect(),
    );
    assert_eq!(
        judged.dropped,
        one_of_each(&[
            "dismiss",
            "close-view",
            "open-view",
            "open-settings",
            "set-query",
            "select"
        ])
    );
}

#[test]
fn select_and_set_query_of_a_refused_tree_are_dropped() {
    let refused = CallKind {
        refused: true,
        ..kind(UpdateEntry::Update, true, true)
    };
    let judged = judge_view_effects(refused, every_view_effect());
    assert!(!names(&judged.ui).contains(&"select"));
    assert!(!names(&judged.ui).contains(&"set-query"));
    assert!(names(&judged.ui).contains(&"dismiss"));
}

#[test]
fn an_extension_effect_is_dropped() {
    let judged = judge_view_effects(
        kind(UpdateEntry::OpenUser, true, true),
        vec![Effect::Extension {
            kind: "later".into(),
            args: Vec::new(),
        }],
    );
    assert!(judged.ui.is_empty());
    assert_eq!(judged.dropped, one_of_each(&["extension"]));
}

#[test]
fn a_call_kind_names_itself_for_the_console() {
    assert_eq!(kind(UpdateEntry::OpenUser, true, true).name(), "open");
    assert_eq!(
        kind(UpdateEntry::OpenUser, false, false).name(),
        "open without a user event"
    );
    assert_eq!(kind(UpdateEntry::Rebuild, false, false).name(), "rebuild");
    assert_eq!(
        kind(UpdateEntry::Update, true, false).name(),
        "update with a user event"
    );
    assert_eq!(
        kind(UpdateEntry::Update, false, false).name(),
        "update without a user event"
    );
}

#[test]
fn a_settings_view_may_show_a_message_and_report_for_its_gadget_and_nothing_else() {
    for (entry, stamped, answers_input) in [
        (UpdateEntry::OpenUser, true, true),
        (UpdateEntry::Update, true, true),
        (UpdateEntry::Update, true, false),
        (UpdateEntry::Update, false, false),
        (UpdateEntry::Rebuild, false, false),
    ] {
        let settings = CallKind {
            surface: torchsnap_gadget_ui::Surface::Settings,
            ..kind(entry, stamped, answers_input)
        };
        let judged = judge_view_effects(settings, every_view_effect());
        assert_eq!(names(&judged.ui), ["show-message"], "{}", settings.name());
        assert_eq!(
            names(&judged.gadget),
            ["rerun-query", "report-problem", "clear-problem"]
        );
        assert_eq!(
            judged.dropped,
            one_of_each(&[
                "dismiss",
                "close-view",
                "open-view",
                "open-settings",
                "set-query",
                "select"
            ])
        );
    }
}

// ---- the calls the host judges ----------------------------

#[test]
fn a_result_action_and_a_shortcut_honour_their_rows_of_the_table() {
    let action = judge(Standing::ResultAction, every_effect());
    assert_eq!(
        action.honoured,
        vec![
            Effect::Dismiss,
            Effect::OpenView(ViewRequest::named("calendar")),
            Effect::OpenSettings,
            Effect::ShowMessage("done".into()),
            Effect::RerunQuery,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem,
        ]
    );
    let shortcut = judge(Standing::Shortcut, every_effect());
    assert_eq!(
        shortcut.honoured,
        vec![
            Effect::OpenView(ViewRequest::named("calendar")),
            Effect::OpenSettings,
            Effect::ShowMessage("done".into()),
            Effect::RerunQuery,
            Effect::ReportProblem("lost".into()),
            Effect::ClearProblem,
        ]
    );
}

#[test]
fn dropped_effects_write_one_warn_per_kind_with_the_count() {
    let (console, collector) = collecting_console();
    let mut dropped = Dropped::default();
    for name in ["dismiss", "close-view", "dismiss"] {
        dropped.add(name);
    }

    dropped.record(
        &console.for_gadget("gadget-a"),
        "a background call",
        NO_MEANING,
    );

    // The collector writes a record of its own as it is turned on.
    let records: Vec<_> = collector
        .records()
        .iter()
        .filter(|record| record.gadget.as_deref() == Some("gadget-a"))
        .map(|record| {
            assert_eq!(record.level, Level::Warn);
            assert_eq!(record.target, "gadget.effect");
            (record.message.clone(), record.fields.clone())
        })
        .collect();
    let line = |count: i64, name: &str| {
        (
            format!(
                "Dropped the {name} effect of a background call, {count} in all: \
                 they have no meaning there"
            ),
            vec![
                ("effect".to_owned(), Value::Text(name.to_owned())),
                ("count".to_owned(), Value::Int(count)),
            ],
        )
    };
    assert_eq!(records, [line(2, "dismiss"), line(1, "close-view")]);
}
