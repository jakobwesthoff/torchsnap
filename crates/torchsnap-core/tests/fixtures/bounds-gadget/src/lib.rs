// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Bounds Test Gadget
//
// `search` misuses the guest on a query keyword; `enable`, the
// `loop` action and the `loop` message compute forever on
// demand. See README.md.
// =========================================================

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{
    CatalogEntry, Guest as SearchGuest, ScoredEntry, SearchResponse,
};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;
use torchsnap::gadget::types::EntryActions;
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
        Ok(())
    }

    fn disable() {}
}

impl SettingEventsGuest for BoundsGadget {
    fn on_setting_changed(key: String, _value: String) {
        if key == "loop_enable" {
            LOOP_ENABLE.store(true, Ordering::SeqCst);
        }
    }
}

impl ShortcutsGuest for BoundsGadget {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

/// A result with a title of the given text.
fn entry(title: String) -> ScoredEntry {
    ScoredEntry {
        id: String::new(),
        title,
        subtitle: None,
        icon: None,
        score: 1,
        title_highlight_positions: Vec::new(),
        subtitle_highlight_positions: Vec::new(),
        actions: EntryActions {
            primary: None,
            secondary: None,
            copy: None,
            reveal: None,
            delete: None,
            open_settings: None,
        },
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

/// Returns `count` results whose titles are all one allocation.
///
/// # Safety
/// The results must never be dropped or freed by the guest: every title
/// claims ownership of the same buffer. The host fails the lift before the
/// guest frees anything.
fn aliased_results(count: usize, title_bytes: usize) -> Vec<ScoredEntry> {
    let mut buffer = std::mem::ManuallyDrop::new(vec![b'a'; title_bytes]);
    let pointer = buffer.as_mut_ptr();
    (0..count)
        .map(|_| {
            // SAFETY: see the function's note; the aliases never reach a free.
            let title = unsafe { String::from_raw_parts(pointer, title_bytes, title_bytes) };
            entry(title)
        })
        .collect()
}

impl SearchGuest for BoundsGadget {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        match query.as_str() {
            "loop" => loop {
                black_box(0u64);
            },
            "sleep-300ms" => {
                std::thread::sleep(std::time::Duration::from_millis(300));
                SearchResponse::Nothing
            }
            "sleep" => {
                std::thread::sleep(std::time::Duration::from_secs(60));
                SearchResponse::Nothing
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
                SearchResponse::Nothing
            }
            "grow-ok" => {
                grow(8 * MIB);
                SearchResponse::Nothing
            }
            "reserve-then-loop" => {
                let mut block: Vec<u8> = Vec::new();
                black_box(block.try_reserve_exact(1024 * MIB).is_err());
                loop {
                    black_box(&mut block);
                }
            }
            "bulk" => SearchResponse::Results(
                (0..1_500)
                    .map(|_| entry("b".repeat(64 * 1024)))
                    .collect(),
            ),
            "alias" => SearchResponse::Results(aliased_results(1_000_000, 64 * 1024)),
            "fill30" => SearchResponse::Results(vec![entry("f".repeat(30 * MIB))]),
            "clip2" => {
                let text = "c".repeat(30 * MIB);
                let _ = black_box(clipboard::write_text(&text));
                let _ = black_box(clipboard::write_text(&text));
                SearchResponse::Nothing
            }
            _ => SearchResponse::Nothing,
        }
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        if command == "loop" {
            loop {
                black_box(0u64);
            }
        }
        Ok(Vec::new())
    }
}

impl MessagingGuest for BoundsGadget {
    fn handle_message(method: String, _payload: String) -> Result<String, String> {
        if method == "loop" {
            loop {
                black_box(0u64);
            }
        }
        Ok(String::new())
    }
}

impl TasksGuest for BoundsGadget {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for BoundsGadget {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // The cases a gadget-events call carries run the same code as the
    // export of their own interface, so the fixture answers a case the
    // way it always answered the old call.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        let mut effects = Vec::new();
        for event in events {
            match event {
                GadgetEvent::Action(command) => {
                    effects.extend(<Self as SearchGuest>::execute(command)?)
                }
                GadgetEvent::Shortcut(id) => {
                    effects.extend(<Self as ShortcutsGuest>::shortcut_pressed(id)?)
                }
                GadgetEvent::Scheduled(id) => <Self as TasksGuest>::run_task(id)?,
                GadgetEvent::SettingChanged(change) => {
                    <Self as SettingEventsGuest>::on_setting_changed(change.key, change.value)
                }
                _ => {}
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}
