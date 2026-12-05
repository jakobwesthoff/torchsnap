// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bounds Test Gadget
//
// `search` misuses the guest on a query keyword; `enable`, the
// `loop` action and the `loop` message compute forever on
// demand. `enable` publishes one catalog entry. See README.md.
// =========================================================

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::catalog::publish;
use torchsnap::gadget::tree::{Node, Prop, Tree, Value};
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::clipboard;

const MIB: usize = 1024 * 1024;

/// Whether `enable()` computes forever, armed by a settings change.
static LOOP_ENABLE: AtomicBool = AtomicBool::new(false);

struct BoundsGadget;

export!(BoundsGadget);

impl LifecycleGuest for BoundsGadget {
    fn enable() -> Result<(), String> {
        while LOOP_ENABLE.load(Ordering::SeqCst) {
            black_box(0u64);
        }
        // The entry a test reads while the lane runs the `loop` action.
        publish(&rows(vec!["Bounded".to_owned()]).results.expect("rows"));
        Ok(())
    }

    fn disable() {}
}

/// An answer with these rows: a `ts.results` tree with one `ts.item` per
/// title.
fn rows(titles: Vec<String>) -> QueryResponse {
    let mut nodes = vec![Node {
        kind: "ts.results".to_owned(),
        key: None,
        props: Vec::new(),
        children: (1..=titles.len() as u32).collect(),
    }];
    nodes.extend(titles.into_iter().enumerate().map(|(index, title)| Node {
        kind: "ts.item".to_owned(),
        key: Some(index.to_string()),
        props: vec![Prop {
            name: "title".to_owned(),
            value: Value::Text(title),
        }],
        children: Vec::new(),
    }));
    QueryResponse {
        results: Some(Tree {
            nodes,
            props: Vec::new(),
        }),
        inline: None,
        wake_gadget: false,
        props: Vec::new(),
    }
}

/// An answer that takes no part in the list.
fn nothing() -> QueryResponse {
    QueryResponse {
        results: None,
        inline: None,
        wake_gadget: false,
        props: Vec::new(),
    }
}

/// Touches every page so the memory is really taken.
fn grow(bytes: usize) {
    let mut block = vec![0u8; bytes];
    for page in block.chunks_mut(4096) {
        page[0] = 1;
    }
    black_box(&block);
}

/// Returns `count` titles that are all one allocation.
///
/// # Safety
/// The titles must never be dropped or freed by the guest: every title
/// claims ownership of the same buffer. The host fails the lift before the
/// guest frees anything.
fn aliased_titles(count: usize, title_bytes: usize) -> Vec<String> {
    let mut buffer = std::mem::ManuallyDrop::new(vec![b'a'; title_bytes]);
    let pointer = buffer.as_mut_ptr();
    (0..count)
        .map(|_| {
            // SAFETY: see the function's note; the aliases never reach a free.
            unsafe { String::from_raw_parts(pointer, title_bytes, title_bytes) }
        })
        .collect()
}

impl QueryGuest for BoundsGadget {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        let query = request.query;
        match query.as_str() {
            "loop" => loop {
                black_box(0u64);
            },
            "sleep-300ms" => {
                std::thread::sleep(std::time::Duration::from_millis(300));
                nothing()
            }
            "sleep" => {
                std::thread::sleep(std::time::Duration::from_secs(60));
                nothing()
            }
            "sleep-loop" => loop {
                // Each wait is a host call; the guest computes almost nothing.
                std::thread::sleep(std::time::Duration::from_millis(10));
            },
            "clip-loop" => {
                // Each write is a host call that returns at once, but the
                // host copies the text out of the guest first.
                let text = "c".repeat(8 * MIB);
                loop {
                    let _ = black_box(clipboard::write_text(&text));
                }
            }
            "grow" => {
                grow(512 * MIB);
                nothing()
            }
            "grow-ok" => {
                grow(8 * MIB);
                nothing()
            }
            "reserve-then-loop" => {
                let mut block: Vec<u8> = Vec::new();
                black_box(block.try_reserve_exact(1024 * MIB).is_err());
                loop {
                    black_box(&mut block);
                }
            }
            "bulk" => rows((0..1_500).map(|_| "b".repeat(64 * 1024)).collect()),
            "alias" => rows(aliased_titles(1_000_000, 64 * 1024)),
            "fill30" => rows(vec!["f".repeat(30 * MIB)]),
            "clip2" => {
                let text = "c".repeat(30 * MIB);
                let _ = black_box(clipboard::write_text(&text));
                let _ = black_box(clipboard::write_text(&text));
                nothing()
            }
            _ => nothing(),
        }
    }
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, _payload: String) -> Result<String, String> {
    if method == "loop" {
        loop {
            black_box(0u64);
        }
    }
    Ok(String::new())
}

fn on_setting_changed(key: String, _value: String) {
    if key == "loop_enable" {
        LOOP_ENABLE.store(true, Ordering::SeqCst);
    }
}

fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
    Err(format!("declares no shortcuts: {id}"))
}

fn run_task(_task_id: String) -> Result<(), String> {
    Ok(())
}

fn execute(command: String) -> Result<Vec<Effect>, String> {
    if command == "loop" {
        loop {
            black_box(0u64);
        }
    }
    if command == "late" {
        // Answers after the launcher stopped waiting for the action, with
        // effects a late answer may and may not still carry out.
        std::thread::sleep(std::time::Duration::from_secs(3));
        return Ok(vec![
            Effect::ShowMessage("done".to_owned()),
            Effect::RerunQuery,
            Effect::OpenSettings,
        ]);
    }
    Ok(Vec::new())
}

impl GadgetEventsGuest for BoundsGadget {
    // Each case runs the fixture's function for it.
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            match event {
                GadgetEvent::Action(command) => match command.split_once('\n') {
                    Some((method, payload)) => effects.push(Effect::ShowMessage(probe(
                        method.to_owned(),
                        payload.to_owned(),
                    )?)),
                    None => effects.extend(execute(command)?),
                },
                GadgetEvent::Shortcut(id) => {
                    effects.extend(shortcut_pressed(id)?)
                }
                GadgetEvent::Scheduled(id) => run_task(id)?,
                GadgetEvent::SettingChanged(change) => {
                    on_setting_changed(change.key, change.value)
                }
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects: vec![effects],
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for BoundsGadget {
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
