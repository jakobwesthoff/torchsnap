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

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{
    Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse,
};
use torchsnap::gadget::catalog::publish;
use torchsnap::gadget::tree::Tree;
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::blobs::Blob;
use torchsnap::host::clipboard::{self, ClipFormat, WriteItem, WriteMarks};
use torchsnap::host::image_types::ImageFormat;

const MIB: usize = 1024 * 1024;

const NO_MARKS: WriteMarks = WriteMarks {
    own_write: false,
    concealed: false,
};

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
        publish(&r#"{"items":[{"item":{"key":"0","title":"Bounded"}}]}"#.to_owned());
        Ok(())
    }

    fn disable() {}
}

/// An answer with `count` rows, each titled with `size` times `letter`. The
/// JSON is written row by row into one string, so the guest holds the tree
/// once.
fn rows(count: usize, size: usize, letter: &str) -> QueryResponse {
    let mut tree = String::with_capacity(count * (size + 48) + 16);
    tree.push_str(r#"{"items":["#);
    for index in 0..count {
        if index > 0 {
            tree.push(',');
        }
        tree.push_str(&format!(r#"{{"item":{{"key":"{index}","title":""#));
        tree.push_str(&letter.repeat(size));
        tree.push_str(r#""}}"#);
    }
    tree.push_str("]}");
    QueryResponse {
        results: Some(tree),
        inline: None,
        wake_gadget: false,
    }
}

/// An answer that takes no part in the list.
fn nothing() -> QueryResponse {
    QueryResponse {
        results: None,
        inline: None,
        wake_gadget: false,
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

impl QueryGuest for BoundsGadget {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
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
                // Each call returns at once, but the host copies the text
                // out of the guest first.
                let text = "c".repeat(8 * MIB);
                loop {
                    copy_as_text(text.as_bytes());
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
            "bulk" => rows(1_500, 64 * 1024, "b"),
            "fill30" => rows(1, 30 * MIB, "f"),
            "clip2" => {
                let text = "c".repeat(30 * MIB);
                copy_as_text(text.as_bytes());
                copy_as_text(text.as_bytes());
                nothing()
            }
            _ => nothing(),
        }
    }
}

/// Writes `text` to the clipboard and looks at no outcome.
fn copy_as_text(text: &[u8]) {
    let content = Blob::new(text);
    let items = [WriteItem {
        format: ClipFormat::Text,
        content: &content,
    }];
    let _ = black_box(clipboard::write(&items, NO_MARKS));
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, payload: String) -> Result<String, String> {
    if method == "loop" {
        loop {
            black_box(0u64);
        }
    }
    if method == "clip-write" {
        let blobs = [
            (ClipFormat::Text, Blob::new(b"bold")),
            (ClipFormat::Html, Blob::new(b"<b>bold</b>")),
            (ClipFormat::Rtf, Blob::new(br"{\rtf1 \b bold}")),
            (ClipFormat::Files, Blob::new(payload.as_bytes())),
            (ClipFormat::Image(ImageFormat::Png), Blob::new(b"\x89PNG\r\n\x1a\n")),
        ];
        let contents: Vec<WriteItem<'_>> = blobs
            .iter()
            .map(|(format, content)| WriteItem {
                format: format.clone(),
                content,
            })
            .collect();
        let marks = WriteMarks {
            own_write: true,
            concealed: true,
        };
        clipboard::write(&contents, marks).map_err(|error| match error {
            clipboard::ClipboardError::Denied(why) | clipboard::ClipboardError::Other(why) => why,
        })?;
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

fn execute(command: String) -> Result<Vec<Effect>, String> {
    if command == "loop" {
        loop {
            black_box(0u64);
        }
    }
    if command == "late" {
        // Answers after the launcher stopped waiting for the action, with
        // effects a late answer may and may not still carry out. The test
        // that runs it gives up waiting 110 ms after it asked, and 300 ms
        // are still almost three times that under any load.
        std::thread::sleep(std::time::Duration::from_millis(300));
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
                GadgetEvent::Shortcut(id) => effects.extend(shortcut_pressed(id)?),
                GadgetEvent::SettingChanged(change) => on_setting_changed(change.key, change.value),
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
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

    fn close(_session: u64) {}
}
