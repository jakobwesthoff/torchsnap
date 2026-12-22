// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use torchsnap_gadget_ui::{Cmd, ExtensionArg, ExtensionValue, Never};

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
        Cmd::extension(
            "future",
            vec![ExtensionArg::new("n", ExtensionValue::Int(3))],
        ),
        Cmd::select_in("pane/history", "row-2"),
    ]);

    let encoded = encode_effects(cmd.into_effects());

    assert!(matches!(encoded[0], wit::Effect::Dismiss));
    assert!(matches!(encoded[1], wit::Effect::CloseView));
    assert!(matches!(
        &encoded[2],
        wit::Effect::OpenView(r)
            if r.view == "history"
                && r.argument.as_deref() == Some("7")
                && r.query.as_deref() == Some("q")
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
                && matches!(e.args.as_slice(), [p] if p.name == "n" && matches!(p.value, wit::ExtensionValue::Int(3)))
    ));
    assert_eq!(encoded.len(), 9);
}

#[test]
fn the_gadget_scope_effects_keep_their_case_and_content() {
    let encoded = encode_effects(vec![
        Effect::RerunQuery,
        Effect::ReportProblem("lost the daemon".into()),
        Effect::ClearProblem,
    ]);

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

    let subscriptions = vec![
        Sub::every("clock", Duration::from_millis(1500), 1_u8),
        Sub::selection(),
        Sub::setting("units"),
        Sub::every("slow", Duration::from_secs(u64::MAX / 1000), 2),
    ];

    let encoded = encode_subscriptions(subscriptions);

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

/// The host keeps the first timer of a repeated key and the first 16 timers
/// of a list, so the SDK hands it the whole list in the gadget's order.
#[test]
fn the_list_crosses_whole_and_in_order_with_a_repeated_key_and_past_sixteen_timers() {
    use std::time::Duration;

    let mut subscriptions: Vec<Sub<u8>> = (0..17)
        .map(|index| Sub::every(format!("t{index:02}"), Duration::from_secs(60), 1))
        .collect();
    subscriptions.insert(1, Sub::every("t00", Duration::from_secs(120), 2));

    let keys: Vec<String> = encode_subscriptions(subscriptions)
        .into_iter()
        .map(|subscription| match subscription {
            wit::Subscription::Every(timer) => format!("{}:{}", timer.key, timer.interval_ms),
            other => panic!("only timers, got {other:?}"),
        })
        .collect();

    assert_eq!(keys.len(), 18);
    assert_eq!(keys[..3], ["t00:60000", "t00:120000", "t01:60000"]);
    assert_eq!(keys[17], "t16:60000");
}

#[test]
fn an_empty_list_encodes_to_no_subscriptions() {
    assert!(encode_subscriptions(Vec::<Sub<u8>>::new()).is_empty());
}

#[test]
fn the_timer_interval_is_in_milliseconds() {
    use std::time::Duration;

    let encoded = encode_subscriptions(vec![Sub::every("t", Duration::from_micros(2_500), 1_u8)]);
    let wit::Subscription::Every(timer) = &encoded[0] else {
        panic!("an every subscription");
    };
    assert_eq!(timer.interval_ms, 2);
}

#[test]
fn the_timer_placement_reaches_the_wire() {
    use std::time::Duration;

    let encode = |sub: Sub<u8>| {
        let encoded = encode_subscriptions(vec![sub]);
        let wit::Subscription::Every(timer) = &encoded[0] else {
            panic!("an every subscription");
        };
        timer.placement
    };
    let every = || Sub::every("t", Duration::from_secs(60), 1_u8);

    assert!(matches!(encode(every()), wit::TimerPlacement::Spread));
    assert!(matches!(
        encode(every().soon_after_start()),
        wit::TimerPlacement::SpreadSoonAfterStart
    ));
    assert!(matches!(
        encode(every().exactly()),
        wit::TimerPlacement::Exactly
    ));
}

#[test]
fn a_command_without_effects_encodes_to_an_empty_list() {
    assert!(encode_effects(Cmd::<Never>::none().into_effects()).is_empty());
}

#[test]
fn every_extension_value_kind_keeps_its_kind() {
    let cases = [
        ExtensionValue::Text("a".into()),
        ExtensionValue::Int(-1),
        ExtensionValue::Float(0.5),
        ExtensionValue::Flag(true),
        ExtensionValue::Texts(vec!["x".into()]),
        ExtensionValue::Ints(vec![2]),
        ExtensionValue::Floats(vec![1.5]),
        ExtensionValue::Data(vec![9]),
    ];
    let kinds: Vec<&str> = cases
        .into_iter()
        .map(|value| match encode_value(value) {
            wit::ExtensionValue::Text(_) => "text",
            wit::ExtensionValue::Int(_) => "int",
            wit::ExtensionValue::Float(_) => "float",
            wit::ExtensionValue::Flag(_) => "flag",
            wit::ExtensionValue::Texts(_) => "texts",
            wit::ExtensionValue::Ints(_) => "ints",
            wit::ExtensionValue::Floats(_) => "floats",
            wit::ExtensionValue::Data(_) => "data",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "text", "int", "float", "flag", "texts", "ints", "floats", "data"
        ]
    );
}
