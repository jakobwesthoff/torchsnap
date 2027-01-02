// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_gadget_ui::ViewRequest;

fn call(entry: UpdateEntry, stamped: bool, answers_input: bool) -> ViewCall {
    ViewCall {
        surface: Surface::Launcher,
        entry,
        stamped,
        answers_input,
        refused: false,
    }
}

/// One of each effect.
fn every_effect() -> Vec<Effect> {
    vec![
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("entry")),
        Effect::OpenSettings,
        Effect::Fail("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::RerunQuery,
        Effect::ReportProblem("p".into()),
        Effect::ClearProblem,
        Effect::Extension {
            kind: "later".into(),
            args: Vec::new(),
        },
    ]
}

/// The names of the effects `call` may ask for, without the gadget-wide
/// ones, which every call may ask for.
fn allowed_of_the_view(call: ViewCall) -> Vec<&'static str> {
    let (gadget_wide, of_the_view): (Vec<_>, Vec<_>) = every_effect()
        .into_iter()
        .filter(|effect| call.allows(effect))
        .partition(Effect::is_gadget_wide);
    let names = |effects: &[Effect]| effects.iter().map(Effect::name).collect::<Vec<_>>();
    assert_eq!(
        names(&gadget_wide),
        ["rerun-query", "report-problem", "clear-problem"],
        "{call:?}"
    );
    names(&of_the_view)
}

#[test]
fn each_view_call_may_ask_for_its_row_of_the_effects_matrix() {
    let all_ui = [
        "dismiss",
        "close-view",
        "open-view",
        "open-settings",
        "fail",
        "set-query",
        "select",
    ];
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::OpenUser, true, true)),
        all_ui
    );
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::OpenUser, false, false)),
        ["fail"],
        "an open without the user's stamp is held to a rebuild's row"
    );
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::Rebuild, false, false)),
        ["fail"]
    );
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::Update, true, true)),
        all_ui
    );
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::Update, true, false)),
        [
            "dismiss",
            "close-view",
            "open-view",
            "fail",
            "set-query",
            "select"
        ],
        "open-settings needs an answer to what the user typed or ran"
    );
    assert_eq!(
        allowed_of_the_view(call(UpdateEntry::Update, false, false)),
        ["close-view", "fail"]
    );
}

#[test]
fn select_and_set_query_of_a_refused_tree_are_not_allowed() {
    let refused = ViewCall {
        refused: true,
        ..call(UpdateEntry::Update, true, true)
    };
    assert_eq!(
        allowed_of_the_view(refused),
        [
            "dismiss",
            "close-view",
            "open-view",
            "open-settings",
            "fail"
        ]
    );
}

#[test]
fn a_view_call_names_itself_for_the_console() {
    assert_eq!(call(UpdateEntry::OpenUser, true, true).name(), "open");
    assert_eq!(
        call(UpdateEntry::OpenUser, false, false).name(),
        "open without a user event"
    );
    assert_eq!(call(UpdateEntry::Rebuild, false, false).name(), "rebuild");
    assert_eq!(
        call(UpdateEntry::Update, true, false).name(),
        "update with a user event"
    );
    assert_eq!(
        call(UpdateEntry::Update, false, false).name(),
        "update without a user event"
    );
}

#[test]
fn a_settings_view_may_fail_and_report_for_its_gadget_and_nothing_else() {
    for (entry, stamped, answers_input) in [
        (UpdateEntry::OpenUser, true, true),
        (UpdateEntry::Update, true, true),
        (UpdateEntry::Update, true, false),
        (UpdateEntry::Update, false, false),
        (UpdateEntry::Rebuild, false, false),
    ] {
        let settings = ViewCall {
            surface: Surface::Settings,
            ..call(entry, stamped, answers_input)
        };
        assert_eq!(
            allowed_of_the_view(settings),
            ["fail"],
            "{}",
            settings.name()
        );
    }
}
