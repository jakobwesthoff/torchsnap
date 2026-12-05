// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui::ViewRequest;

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
fn every_effect() -> Vec<Effect> {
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
    let ui = |kind: CallKind| names(&judge_view_effects(kind, every_effect()).ui);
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
            let judged = judge_view_effects(kind(entry, stamped, false), every_effect());
            assert_eq!(
                names(&judged.gadget),
                ["rerun-query", "report-problem", "clear-problem"],
                "{entry:?} {stamped}"
            );
        }
    }
}

#[test]
fn what_a_call_may_not_ask_for_is_dropped_by_name() {
    let judged = judge_view_effects(kind(UpdateEntry::Rebuild, false, false), every_effect());
    assert_eq!(
        judged.dropped,
        [
            "dismiss",
            "close-view",
            "open-view",
            "open-settings",
            "set-query",
            "select"
        ]
    );
}

#[test]
fn select_and_set_query_of_a_refused_tree_are_dropped() {
    let refused = CallKind {
        refused: true,
        ..kind(UpdateEntry::Update, true, true)
    };
    let judged = judge_view_effects(refused, every_effect());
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
    assert_eq!(judged.dropped, ["extension"]);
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
        let judged = judge_view_effects(settings, every_effect());
        assert_eq!(names(&judged.ui), ["show-message"], "{}", settings.name());
        assert_eq!(
            names(&judged.gadget),
            ["rerun-query", "report-problem", "clear-problem"]
        );
        assert_eq!(
            judged.dropped,
            [
                "dismiss",
                "close-view",
                "open-view",
                "open-settings",
                "set-query",
                "select"
            ]
        );
    }
}

#[test]
fn each_kind_of_view_event_is_written_as_its_kind_and_its_identifying_part() {
    let text = |event: QueuedEvent| event.to_string();

    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Query("zt".into()))),
        "query zt"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Selected(Some(Selection {
            stop_key_path: "list".into(),
            key: "net-7".into()
        })))),
        "selection net-7"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Selected(None))),
        "selection none"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Action("open:42".into()))),
        "action open:42"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Tick("refresh".into()))),
        "tick refresh"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Setting {
            key: "manual_token".into(),
            value: "abc".into()
        })),
        "setting manual_token=abc"
    );
    assert_eq!(
        text(QueuedEvent::Ui(UiEvent::Message("hello".into()))),
        "message hello"
    );
    assert_eq!(text(QueuedEvent::Completed(12)), "completed");
    assert_eq!(text(QueuedEvent::TaskDone(3)), "task #3");
}

#[test]
fn a_session_thread_is_the_session_kind_and_the_session_number() {
    assert_eq!(session_thread(SessionId(7)).to_string(), "session:7");
    assert_ne!(session_thread(SessionId(7)), session_thread(SessionId(8)));
}
