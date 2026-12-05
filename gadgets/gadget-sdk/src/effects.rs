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
        Effect::Select(target) => wit::Effect::Select(wit::SelectTarget {
            stop_key_path: target.stop_key_path,
            key: target.key,
        }),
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
#[path = "effects_tests.rs"]
mod tests;
