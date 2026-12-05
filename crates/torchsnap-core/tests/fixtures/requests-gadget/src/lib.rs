// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Requests Test Gadget
//
// Starts a one-hour sleep from the exports a test asks for and says
// what the host answered. Every other export is a no-op.
// =========================================================

use std::sync::Mutex;

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::tree::Tree;
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::requests;

const HOUR_MS: u32 = 3_600_000;

/// What `describe` recorded, oldest first.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct RequestsGadget;

export!(RequestsGadget);

/// Tries to start the sleep and says what the host answered.
fn try_sleep() -> String {
    use torchsnap::host::requests::StartError;
    match requests::start_sleep(HOUR_MS) {
        Ok(_) => "started".to_owned(),
        Err(StartError::NotInCall) => "not-in-call".to_owned(),
        Err(
            StartError::PermissionDenied(text)
            | StartError::InvalidArgument(text)
            | StartError::Busy(text)
            | StartError::Other(text),
        ) => text,
    }
}

/// What the settings action `item` answers.
fn settings_action_effects(item: &str) -> Vec<Effect> {
    match item {
        "blank" => vec![Effect::ShowMessage("  ".to_owned())],
        "clear-problem" => vec![Effect::ClearProblem],
        "dismiss" => vec![Effect::Dismiss],
        "problem" => vec![Effect::ReportProblem("it broke".to_owned())],
        "refresh" => vec![Effect::RerunQuery],
        "two-messages" => vec![
            Effect::ShowMessage("first failure".to_owned()),
            Effect::ShowMessage("second failure".to_owned()),
        ],
        _ => Vec::new(),
    }
}

/// The rows of a stats answer: one `ts.facts` node.
fn facts(rows: Vec<(String, String)>) -> Tree {
    use torchsnap::gadget::tree::{Node, Prop, Value};
    let (labels, values): (Vec<String>, Vec<String>) = rows.into_iter().unzip();
    Tree {
        nodes: vec![Node {
            kind: "ts.facts".to_owned(),
            key: None,
            props: vec![
                Prop {
                    name: "labels".to_owned(),
                    value: Value::Texts(labels),
                },
                Prop {
                    name: "values".to_owned(),
                    value: Value::Texts(values),
                },
            ],
            children: Vec::new(),
        }],
        props: Vec::new(),
    }
}

impl LifecycleGuest for RequestsGadget {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for RequestsGadget {
    fn describe() -> QueryInfo {
        let answer = try_sleep();
        LOG.lock()
            .expect("the guest is single threaded")
            .push(format!("describe: {answer}"));
        QueryInfo {
            prefixes: vec!["rq:".to_owned()],
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let query = request.query;
        if query == "go" {
            try_sleep();
        }
        QueryResponse {
            results: None,
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

impl GadgetEventsGuest for RequestsGadget {
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        // A settings action answers the effects its name says, unfiltered:
        // the SDK would have judged some of them before the host sees them.
        let effects = events
            .iter()
            .flat_map(|event| match event {
                GadgetEvent::SettingsAction(item) => settings_action_effects(item),
                _ => Vec::new(),
            })
            .collect();
        Ok(GadgetUpdate {
            effects: vec![effects],
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(request: StatsRequest) -> Result<Tree, String> {
        let item = request.item;
        match item.as_str() {
            "start" => Ok(facts(vec![("start".to_owned(), try_sleep())])),
            "log" => Ok(facts(
                LOG.lock()
                    .expect("the guest is single threaded")
                    .iter()
                    .enumerate()
                    .map(|(index, line)| (index.to_string(), line.clone()))
                    .collect(),
            )),
            other => Err(format!("unknown item {other}")),
        }
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for RequestsGadget {
    fn describe() -> Vec<torchsnap::gadget::ui_types::ViewInfo> {
        Vec::new()
    }

    fn open(
        _session: u64,
        _request: torchsnap::gadget::ui_types::OpenRequest,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn update(
        _session: u64,
        _events: Vec<torchsnap::gadget::ui_types::Event>,
        _state: torchsnap::gadget::ui_types::HostState,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
