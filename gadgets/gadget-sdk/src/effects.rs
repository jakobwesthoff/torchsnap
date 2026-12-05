// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Encoding of a gadget's [`Cmd`](torchsnap_gadget_ui::Cmd) into the effects of the
//! WIT boundary.

use torchsnap_gadget_ui::{Effect, Prop, Sub, SubEntry, Value, ViewRequest};

use crate::torchsnap::gadget::tree as wit_tree;
use crate::torchsnap::gadget::ui_types as wit;

fn encode_value(value: Value) -> wit_tree::Value {
    match value {
        Value::Text(v) => wit_tree::Value::Text(v),
        Value::Int(v) => wit_tree::Value::Int(v),
        Value::Float(v) => wit_tree::Value::Float(v),
        Value::Flag(v) => wit_tree::Value::Flag(v),
        Value::Nodes(v) => wit_tree::Value::Nodes(v),
        Value::Texts(v) => wit_tree::Value::Texts(v),
        Value::Ints(v) => wit_tree::Value::Ints(v),
        Value::Floats(v) => wit_tree::Value::Floats(v),
        Value::Data(v) => wit_tree::Value::Data(v),
    }
}

pub(crate) fn encode_prop(prop: Prop) -> wit_tree::Prop {
    wit_tree::Prop {
        name: prop.name,
        value: encode_value(prop.value),
    }
}

fn encode_view_request(request: ViewRequest) -> wit::ViewRequest {
    wit::ViewRequest {
        view: request.view,
        argument: request.argument,
        query: request.query,
        props: Vec::new(),
    }
}

fn encode_effect(effect: Effect) -> wit::Effect {
    match effect {
        Effect::Dismiss => wit::Effect::Dismiss,
        Effect::CloseView => wit::Effect::CloseView,
        Effect::OpenView(request) => wit::Effect::OpenView(encode_view_request(request)),
        Effect::OpenSettings => wit::Effect::OpenSettings,
        Effect::ShowMessage(text) => wit::Effect::ShowMessage(text),
        Effect::SetQuery(text) => wit::Effect::SetQuery(text),
        Effect::Select(key) => wit::Effect::Select(key),
        Effect::RerunQuery => wit::Effect::RerunQuery,
        Effect::ReportProblem(text) => wit::Effect::ReportProblem(text),
        Effect::ClearProblem => wit::Effect::ClearProblem,
        Effect::Extension { kind, args } => wit::Effect::Extension(wit::Extension {
            kind,
            args: args.into_iter().map(encode_prop).collect(),
        }),
        // An effect a later model crate adds that this SDK does not know
        // goes across as an extension of its name, which the host drops
        // with a warn record that names it.
        other => wit::Effect::Extension(wit::Extension {
            kind: other.name().to_owned(),
            args: Vec::new(),
        }),
    }
}

/// The subscriptions of the gadget, in the order it listed them.
pub(crate) fn encode_subscriptions<M>(sub: Sub<M>) -> Vec<wit::Subscription> {
    sub.into_entries()
        .into_iter()
        .map(|entry| match entry {
            SubEntry::Every(timer) => wit::Subscription::Every(wit::Timer {
                key: timer.key().to_owned(),
                interval_ms: u32::try_from(timer.interval().as_millis()).unwrap_or(u32::MAX),
                props: Vec::new(),
            }),
            SubEntry::Selection => wit::Subscription::Selection,
            SubEntry::Setting(key) => wit::Subscription::Setting(key),
            // A kind a later model crate adds, which this SDK cannot name:
            // the host drops an extension it does not know, with a warn
            // record.
            _ => wit::Subscription::Extension(wit::Extension {
                kind: "unknown".to_owned(),
                args: Vec::new(),
            }),
        })
        .collect()
}

/// The effects of each command in the order given, encoded: one list per
/// command.
pub(crate) fn encode_effects(commands: Vec<Vec<Effect>>) -> Vec<Vec<wit::Effect>> {
    commands
        .into_iter()
        .map(|effects| effects.into_iter().map(encode_effect).collect())
        .collect()
}

#[cfg(test)]
mod tests {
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
        assert!(matches!(&encoded[6], wit::Effect::Select(k) if k == "row-1"));
        assert!(matches!(
            &encoded[7],
            wit::Effect::Extension(e)
                if e.kind == "future"
                    && matches!(e.args.as_slice(), [p] if p.name == "n" && matches!(p.value, wit_tree::Value::Int(3)))
        ));
        assert_eq!(encoded.len(), 8);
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
            Value::Nodes(vec![1]),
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
                wit_tree::Value::Nodes(_) => "nodes",
                wit_tree::Value::Texts(_) => "texts",
                wit_tree::Value::Ints(_) => "ints",
                wit_tree::Value::Floats(_) => "floats",
                wit_tree::Value::Data(_) => "data",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "text", "int", "float", "flag", "nodes", "texts", "ints", "floats", "data"
            ]
        );
    }
}
