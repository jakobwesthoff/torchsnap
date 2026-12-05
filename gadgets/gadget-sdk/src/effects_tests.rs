// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_ui::{Cmd, Never};

use super::*;

#[test]
fn every_effect_keeps_its_case_and_content() {
    let cmd = Cmd::<Never>::batch([
        Cmd::dismiss(),
        Cmd::close_view(),
        Cmd::open_view(ViewRequest::named("history").argument("7").query("q")),
        Cmd::open_settings(),
        Cmd::show_message("done"),
        Cmd::set_query("abc"),
        Cmd::select("row-1"),
        Cmd::extension("future", vec![Prop::new("n", Value::Int(3))]),
        Cmd::select_in("pane/history", "row-2"),
    ]);

    let encoded: Vec<_> = encode_effects(cmd.into_effects())
        .into_iter()
        .flatten()
        .collect();

    assert!(matches!(encoded[0], wit::Effect::Dismiss));
    assert!(matches!(encoded[1], wit::Effect::CloseView));
    assert!(matches!(
        &encoded[2],
        wit::Effect::OpenView(r)
            if r.view == "history"
                && r.argument.as_deref() == Some("7")
                && r.query.as_deref() == Some("q")
                && r.props.is_empty()
    ));
    assert!(matches!(encoded[3], wit::Effect::OpenSettings));
    assert!(matches!(&encoded[4], wit::Effect::ShowMessage(t) if t == "done"));
    assert!(matches!(&encoded[5], wit::Effect::SetQuery(t) if t == "abc"));
    assert!(matches!(
        &encoded[6],
        wit::Effect::Select(t) if t.key == "row-1" && t.stop_key_path.is_none()
    ));
    assert!(matches!(
        &encoded[8],
        wit::Effect::Select(t)
            if t.key == "row-2" && t.stop_key_path.as_deref() == Some("pane/history")
    ));
    assert!(matches!(
        &encoded[7],
        wit::Effect::Extension(e)
            if e.kind == "future"
                && matches!(e.args.as_slice(), [p] if p.name == "n" && matches!(p.value, wit_tree::Value::Int(3)))
    ));
    assert_eq!(encoded.len(), 9);
}

#[test]
fn the_gadget_scope_effects_keep_their_case_and_content() {
    let encoded: Vec<_> = encode_effects(vec![vec![
        Effect::RerunQuery,
        Effect::ReportProblem("lost the daemon".into()),
        Effect::ClearProblem,
    ]])
    .into_iter()
    .flatten()
    .collect();

    assert!(matches!(encoded[0], wit::Effect::RerunQuery));
    assert!(matches!(&encoded[1], wit::Effect::ReportProblem(t) if t == "lost the daemon"));
    assert!(
        matches!(encoded[2], wit::Effect::ClearProblem),
        "{:?}",
        encoded[2]
    );
    assert_eq!(encoded.len(), 3);
}

#[test]
fn every_subscription_keeps_its_case_key_and_interval() {
    use std::time::Duration;

    let sub = Sub::batch([
        Sub::every("clock", Duration::from_millis(1500), 1_u8),
        Sub::selection(),
        Sub::setting("units"),
        Sub::every("slow", Duration::from_secs(u64::MAX / 1000), 2),
    ]);

    let encoded = encode_subscriptions(sub);

    assert!(matches!(
        &encoded[0],
        wit::Subscription::Every(t) if t.key == "clock" && t.interval_ms == 1500
    ));
    assert!(matches!(encoded[1], wit::Subscription::Selection));
    assert!(matches!(&encoded[2], wit::Subscription::Setting(k) if k == "units"));
    assert!(matches!(
        &encoded[3],
        wit::Subscription::Every(t) if t.interval_ms == u32::MAX
    ));
}

#[test]
fn a_timer_keeps_its_props() {
    use std::time::Duration;

    let encoded = encode_subscriptions(Sub::every("clock", Duration::from_secs(2), 1_u8));
    let wit::Subscription::Every(timer) = &encoded[0] else {
        panic!("an every subscription");
    };
    assert_eq!(timer.interval_ms, 2000);
    assert!(timer.props.is_empty());
}

#[test]
fn the_timer_interval_is_in_milliseconds() {
    use std::time::Duration;

    let encoded = encode_subscriptions(Sub::every("t", Duration::from_micros(2_500), 1_u8));
    let wit::Subscription::Every(timer) = &encoded[0] else {
        panic!("an every subscription");
    };
    assert_eq!(timer.interval_ms, 2);
}

#[test]
fn a_command_without_effects_encodes_to_an_empty_list() {
    assert!(encode_effects(Cmd::<Never>::none().into_effects()).is_empty());
}

#[test]
fn every_value_kind_keeps_its_kind() {
    let cases = [
        Value::Text("a".into()),
        Value::Int(-1),
        Value::Float(0.5),
        Value::Flag(true),
        Value::Texts(vec!["x".into()]),
        Value::Ints(vec![2]),
        Value::Floats(vec![1.5]),
        Value::Data(vec![9]),
    ];
    let kinds: Vec<&str> = cases
        .into_iter()
        .map(|value| match encode_value(value) {
            wit_tree::Value::Text(_) => "text",
            wit_tree::Value::Int(_) => "int",
            wit_tree::Value::Float(_) => "float",
            wit_tree::Value::Flag(_) => "flag",
            wit_tree::Value::Texts(_) => "texts",
            wit_tree::Value::Ints(_) => "ints",
            wit_tree::Value::Floats(_) => "floats",
            wit_tree::Value::Data(_) => "data",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "text", "int", "float", "flag", "texts", "ints", "floats", "data"
        ]
    );
}
