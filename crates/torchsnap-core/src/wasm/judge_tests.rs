// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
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
    let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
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
    let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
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
    let names: Vec<_> = judged.dropped.iter().map(|(name, _)| *name).collect();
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
    assert_eq!(judged.dropped, vec![("show-message", 2)]);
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
    assert_eq!(judged.dropped, vec![("dismiss", 2)]);
}

#[test]
fn no_effects_give_an_empty_verdict() {
    assert_eq!(judge_background(true, vec![]), Judged::default());
}
