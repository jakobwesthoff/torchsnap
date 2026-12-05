// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::ExtensionValue;

#[test]
fn every_effect_has_a_kebab_case_name_for_logs() {
    let cases = [
        (Effect::Dismiss, "dismiss"),
        (Effect::CloseView, "close-view"),
        (Effect::OpenView(ViewRequest::named("v")), "open-view"),
        (Effect::OpenSettings, "open-settings"),
        (Effect::ShowMessage("m".into()), "show-message"),
        (Effect::SetQuery("q".into()), "set-query"),
        (Effect::Select("k".into()), "select"),
        (Effect::RerunQuery, "rerun-query"),
        (Effect::ReportProblem("p".into()), "report-problem"),
        (Effect::ClearProblem, "clear-problem"),
        (
            Effect::Extension {
                kind: "k".into(),
                args: Vec::new(),
            },
            "extension",
        ),
    ];
    for (effect, name) in cases {
        assert_eq!(effect.name(), name);
    }
}

#[test]
fn none_has_no_effects() {
    assert_eq!(Cmd::<Never>::none().effects(), []);
    assert_eq!(Cmd::<Never>::default(), Cmd::none());
}

#[test]
fn each_constructor_yields_its_effect() {
    let request = ViewRequest::named("history").argument("7").query("abc");
    let cases: Vec<(Cmd<Never>, Effect)> = vec![
        (Cmd::dismiss(), Effect::Dismiss),
        (Cmd::close_view(), Effect::CloseView),
        (Cmd::open_view(request.clone()), Effect::OpenView(request)),
        (Cmd::open_settings(), Effect::OpenSettings),
        (Cmd::show_message("hi"), Effect::ShowMessage("hi".into())),
        (Cmd::set_query("q"), Effect::SetQuery("q".into())),
        (Cmd::select("row-1"), Effect::Select("row-1".into())),
        (
            Cmd::select_in("history", "row-1"),
            Effect::Select(SelectTarget {
                stop_key_path: Some("history".into()),
                key: "row-1".into(),
            }),
        ),
        (Cmd::rerun_query(), Effect::RerunQuery),
        (
            Cmd::report_problem("daemon gone"),
            Effect::ReportProblem("daemon gone".into()),
        ),
        (Cmd::clear_problem(), Effect::ClearProblem),
        (
            Cmd::extension(
                "later",
                vec![ExtensionArg::new("n", ExtensionValue::Int(3))],
            ),
            Effect::Extension {
                kind: "later".into(),
                args: vec![ExtensionArg::new("n", ExtensionValue::Int(3))],
            },
        ),
    ];
    for (cmd, effect) in cases {
        assert_eq!(cmd.effects(), std::slice::from_ref(&effect), "{effect:?}");
        assert_eq!(cmd.effect_groups(), [vec![effect.clone()]]);
        assert_eq!(cmd.into_effects(), vec![vec![effect]]);
    }
}

#[test]
fn batch_keeps_the_order_of_its_commands() {
    let cmd = Cmd::<Never>::batch([Cmd::show_message("a"), Cmd::none(), Cmd::dismiss()]);
    assert_eq!(
        cmd.effects(),
        [Effect::ShowMessage("a".into()), Effect::Dismiss]
    );
}

#[test]
fn a_view_request_starts_without_argument_and_query() {
    let request = ViewRequest::named("history");
    assert_eq!(request.view, "history");
    assert_eq!(request.argument, None);
    assert_eq!(request.query, None);
    let request = request.argument("7").query("abc");
    assert_eq!(request.argument.as_deref(), Some("7"));
    assert_eq!(request.query.as_deref(), Some("abc"));
}

#[test]
fn a_command_needs_nothing_of_its_message_type() {
    struct NoTraits;
    let cmd: Cmd<NoTraits> = Cmd::dismiss();
    assert_eq!(cmd, Cmd::dismiss());
    assert!(format!("{cmd:?}").contains("Dismiss"));
}

/// Runs a future that needs no wake-up to its output.
fn ready<T>(work: Pin<Box<dyn Future<Output = T>>>) -> T {
    let mut work = work;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match work.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the future was not ready"),
    }
}

#[test]
fn a_task_names_its_key_and_carries_no_effect() {
    let cmd = Cmd::task("poll", async { 7_u32 });

    assert_eq!(cmd.effects(), []);
    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["poll"]);
    let (effects, tasks) = cmd.into_parts();
    assert!(effects.is_empty());
    let [spec] = <[TaskSpec<u32>; 1]>::try_from(tasks)
        .ok()
        .expect("one task");
    assert_eq!(spec.kind(), TaskKind::Message);
    let TaskWork::Message(work) = spec.work else {
        panic!("a message task");
    };
    assert_eq!(ready(work), 7);
}

#[test]
fn a_run_task_has_no_message_and_reports_its_result() {
    let cmd = Cmd::<Never>::run("refresh", async { Err("offline".to_owned()) });

    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["refresh"]);
    let (_, mut tasks) = cmd.into_parts();
    let spec = tasks.pop().expect("one task");
    assert_eq!(spec.kind(), TaskKind::Run);
    let TaskWork::Run(work) = spec.work else {
        panic!("a run task");
    };
    assert_eq!(ready(work), Err("offline".to_owned()));
}

#[test]
fn cancel_names_a_key_and_starts_nothing() {
    let cmd = Cmd::<Never>::cancel("poll");

    let (effects, tasks) = cmd.into_parts();
    assert!(effects.is_empty());
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].key, "poll");
    assert_eq!(tasks[0].kind(), TaskKind::Cancel);
}

fn ext(args: Vec<ExtensionArg>) -> Effect {
    Effect::Extension {
        kind: "later".into(),
        args,
    }
}

#[test]
fn an_extension_is_required_unless_it_is_marked_optional() {
    let optional = |flag| vec![ExtensionArg::new("optional", ExtensionValue::Flag(flag))];
    assert_eq!(ext(Vec::new()).required_extension(), Some("later"));
    assert_eq!(ext(optional(false)).required_extension(), Some("later"));
    assert_eq!(ext(optional(true)).required_extension(), None);
    // The mark is a flag: the text "true" does not count.
    let text = vec![ExtensionArg::new(
        "optional",
        ExtensionValue::Text("true".into()),
    )];
    assert_eq!(ext(text).required_extension(), Some("later"));
    // Other arguments do not mark it.
    let other = vec![ExtensionArg::new("n", ExtensionValue::Int(1))];
    assert_eq!(ext(other).required_extension(), Some("later"));
    assert_eq!(Effect::Dismiss.required_extension(), None);
    assert_eq!(Effect::ShowMessage("m".into()).required_extension(), None);
}

#[test]
fn retain_commands_keeps_the_commands_the_test_accepts_and_the_tasks() {
    let cmd = Cmd::<u8>::batch([
        Cmd::from_effects(vec![Effect::Dismiss, ext(Vec::new())]),
        Cmd::show_message("kept"),
        Cmd::task("k", async { 1_u8 }),
    ])
    .retain_commands(|command| command.iter().all(|e| e.required_extension().is_none()));
    assert_eq!(
        cmd.effect_groups(),
        [vec![Effect::ShowMessage("kept".into())]]
    );
    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["k"]);
}

#[test]
fn a_batch_keeps_its_commands_apart() {
    let cmd = Cmd::<Never>::batch([
        Cmd::from_effects(vec![Effect::Dismiss, Effect::RerunQuery]),
        Cmd::none(),
        Cmd::show_message("a"),
    ]);
    assert_eq!(
        cmd.effect_groups(),
        [
            vec![Effect::Dismiss, Effect::RerunQuery],
            vec![Effect::ShowMessage("a".into())],
        ]
    );
}

#[test]
fn a_batch_of_batches_keeps_every_command_apart() {
    let inner = Cmd::<Never>::batch([Cmd::dismiss(), Cmd::rerun_query()]);
    let cmd = Cmd::batch([inner, Cmd::show_message("a")]);
    assert_eq!(cmd.effect_groups().len(), 3);
}

#[test]
fn a_command_that_asks_for_nothing_has_no_group() {
    assert!(Cmd::<Never>::none().effect_groups().is_empty());
    assert!(
        Cmd::<Never>::from_effects(Vec::new())
            .effect_groups()
            .is_empty()
    );
}

#[test]
fn retain_effects_drops_a_group_it_empties() {
    let cmd = Cmd::<Never>::batch([
        Cmd::from_effects(vec![Effect::Dismiss, Effect::RerunQuery]),
        Cmd::dismiss(),
    ])
    .retain_effects(|effect| matches!(effect, Effect::RerunQuery));
    assert_eq!(cmd.effect_groups(), [vec![Effect::RerunQuery]]);
}

#[test]
fn batch_keeps_the_order_of_tasks_and_effects_apart() {
    let cmd = Cmd::batch([
        Cmd::task("b", async { 1_u8 }),
        Cmd::show_message("m"),
        Cmd::task("a", async { 2 }),
        Cmd::dismiss(),
    ]);

    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["b", "a"]);
    assert_eq!(
        cmd.effects(),
        [Effect::ShowMessage("m".into()), Effect::Dismiss]
    );
}

#[test]
fn a_later_task_under_the_same_key_replaces_the_earlier_one_of_the_batch() {
    let cmd = Cmd::batch([
        Cmd::task("poll", async { 1_u8 }),
        Cmd::task("other", async { 2 }),
        Cmd::run("poll", async { Ok(()) }),
    ]);

    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["other", "poll"]);
    let (_, tasks) = cmd.into_parts();
    assert_eq!(tasks[1].kind(), TaskKind::Run);
}

#[test]
fn a_cancel_after_a_task_of_the_same_key_leaves_only_the_cancel() {
    let cmd = Cmd::batch([Cmd::task("poll", async { 1_u8 }), Cmd::cancel("poll")]);

    let (_, tasks) = cmd.into_parts();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].kind(), TaskKind::Cancel);
}

#[test]
fn commands_compare_by_effects_and_by_kind_and_key_of_their_tasks() {
    let same = |a: Cmd<u8>, b: Cmd<u8>| a == b;

    assert!(same(
        Cmd::task("k", async { 1 }),
        Cmd::task("k", async { 2 })
    ));
    assert!(!same(
        Cmd::task("k", async { 1 }),
        Cmd::task("other", async { 1 })
    ));
    assert!(!same(
        Cmd::task("k", async { 1 }),
        Cmd::run("k", async { Ok(()) })
    ));
    assert!(!same(Cmd::task("k", async { 1 }), Cmd::none()));
    assert!(!same(
        Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1 })]),
        Cmd::task("k", async { 1 })
    ));
}

#[test]
fn debug_lists_the_tasks_by_kind_and_key() {
    let cmd = Cmd::batch([Cmd::task("poll", async { 1_u8 }), Cmd::cancel("old")]);

    let text = format!("{cmd:?}");

    assert!(text.contains("Message:poll"), "{text}");
    assert!(text.contains("Cancel:old"), "{text}");
}

#[test]
fn take_tasks_leaves_the_effects_and_empties_the_tasks() {
    let mut cmd = Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1_u8 })]);

    let tasks = cmd.take_tasks();

    assert_eq!(tasks.len(), 1);
    assert_eq!(cmd.task_keys().count(), 0);
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
}

#[test]
fn retain_effects_filters_the_effects_and_keeps_the_tasks() {
    let cmd = Cmd::batch([
        Cmd::dismiss(),
        Cmd::rerun_query(),
        Cmd::task("k", async { 1_u8 }),
    ])
    .retain_effects(|effect| matches!(effect, Effect::RerunQuery));

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert_eq!(cmd.task_keys().collect::<Vec<_>>(), ["k"]);
}

#[test]
fn from_effects_keeps_the_effects_in_order_and_has_no_task() {
    let cmd = Cmd::<Never>::from_effects(vec![Effect::RerunQuery, Effect::Dismiss]);

    assert_eq!(cmd.effects(), [Effect::RerunQuery, Effect::Dismiss]);
    assert_eq!(cmd.task_keys().count(), 0);
}

#[test]
fn into_effects_drops_the_tasks() {
    let cmd = Cmd::batch([Cmd::dismiss(), Cmd::task("k", async { 1_u8 })]);

    assert_eq!(cmd.into_effects(), vec![vec![Effect::Dismiss]]);
}

#[test]
fn a_never_message_reads_from_nothing() {
    let read: Result<crate::Never, _> = serde_json::from_str("null");
    assert!(
        read.is_err(),
        "no JSON stands for a value of a type without values"
    );
}

// =========================================================
// The effect table
// =========================================================

/// One effect of every case, in the order of `names`.
fn one_of_each_effect() -> Vec<Effect> {
    vec![
        Effect::Dismiss,
        Effect::CloseView,
        Effect::OpenView(ViewRequest::named("v")),
        Effect::OpenSettings,
        Effect::ShowMessage("m".into()),
        Effect::SetQuery("q".into()),
        Effect::Select("k".into()),
        Effect::RerunQuery,
        Effect::ReportProblem("p".into()),
        Effect::ClearProblem,
        Effect::Extension {
            kind: "k".into(),
            args: Vec::new(),
        },
    ]
}

/// The names of the effects `standing` honours, in the order of the cases.
fn honoured_names(standing: Standing) -> Vec<&'static str> {
    one_of_each_effect()
        .iter()
        .filter(|effect| effect.honoured_in(standing))
        .map(Effect::name)
        .collect()
}

const GADGET_WIDE: [&str; 3] = ["rerun-query", "report-problem", "clear-problem"];

#[test]
fn a_search_honours_no_effect_at_all() {
    assert_eq!(honoured_names(Standing::Search), Vec::<&str>::new());
}

#[test]
fn a_background_call_honours_only_the_effects_about_the_gadget() {
    assert_eq!(honoured_names(Standing::Background), GADGET_WIDE);
}

#[test]
fn a_stamped_task_may_also_dismiss_and_show_a_message() {
    assert_eq!(
        honoured_names(Standing::StampedTask),
        [
            "dismiss",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

#[test]
fn a_result_action_may_dismiss_open_a_view_open_settings_and_show_a_message() {
    assert_eq!(
        honoured_names(Standing::ResultAction),
        [
            "dismiss",
            "open-view",
            "open-settings",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

#[test]
fn a_shortcut_may_open_a_view_or_settings() {
    assert_eq!(
        honoured_names(Standing::Shortcut),
        [
            "open-view",
            "open-settings",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

#[test]
fn a_settings_action_may_open_settings_and_show_a_message() {
    assert_eq!(
        honoured_names(Standing::SettingsAction),
        [
            "open-settings",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

#[test]
fn a_view_call_that_answers_input_honours_every_effect_but_an_extension() {
    let expected: Vec<&str> = one_of_each_effect()
        .iter()
        .map(Effect::name)
        .filter(|name| *name != "extension")
        .collect();
    assert_eq!(honoured_names(Standing::ViewAnswering), expected);
}

#[test]
fn a_view_call_with_a_user_event_but_no_input_may_not_open_settings() {
    let expected: Vec<&str> = one_of_each_effect()
        .iter()
        .map(Effect::name)
        .filter(|name| !matches!(*name, "extension" | "open-settings"))
        .collect();
    assert_eq!(honoured_names(Standing::ViewUserEvent), expected);
}

#[test]
fn a_view_update_without_a_user_event_may_show_a_message_or_go_back() {
    assert_eq!(
        honoured_names(Standing::ViewUnstampedUpdate),
        [
            "close-view",
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

#[test]
fn a_view_rebuild_may_only_show_a_message() {
    assert_eq!(
        honoured_names(Standing::ViewMessageOnly),
        [
            "show-message",
            "rerun-query",
            "report-problem",
            "clear-problem"
        ]
    );
}

/// Keys are unique only among siblings, so `select` may name the stop
/// (F19); a bare key selects in the first stop in tree order that holds it.
#[test]
fn a_select_target_names_its_stop_or_none() {
    let bare = SelectTarget::from("clip-2");
    assert_eq!((bare.stop_key_path, bare.key.as_str()), (None, "clip-2"));
    let named = SelectTarget::in_stop("pane/history", "clip-2");
    assert_eq!(named.stop_key_path.as_deref(), Some("pane/history"));
    assert_eq!(named.key, "clip-2");
}
