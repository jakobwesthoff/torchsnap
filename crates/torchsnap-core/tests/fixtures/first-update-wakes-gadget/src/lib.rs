// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// First-Update-Wakes Test Gadget
//
// Variant of `minimal-gadget` whose first `gadget-events.update` (the call
// with no events that the enable flow makes) sets `wake-gadget`. The next
// call with no events answers a `refresh-search` effect, so a test can see
// that the wake was honoured.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{CatalogEntry, Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use torchsnap::gadget::ui_types::Effect;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

struct FirstUpdateWakesPlugin;

export!(FirstUpdateWakesPlugin);

impl LifecycleGuest for FirstUpdateWakesPlugin {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SettingEventsGuest for FirstUpdateWakesPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for FirstUpdateWakesPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for FirstUpdateWakesPlugin {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(_command: String) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }
}

impl MessagingGuest for FirstUpdateWakesPlugin {
    fn handle_message(_method: String, _payload: String) -> Result<String, String> {
        Ok(String::new())
    }
}

impl TasksGuest for FirstUpdateWakesPlugin {
    fn run_task(_task_id: String) -> Result<(), String> {
        Ok(())
    }
}

impl GadgetEventsGuest for FirstUpdateWakesPlugin {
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
        let mut wake_gadget = false;
        if events.is_empty() {
            // The first call with no events asks for another one. The
            // second answers with the effect a test waits for.
            static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                wake_gadget = true;
            } else {
                effects.push(Effect::RefreshSearch);
            }
        }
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
            wake_gadget,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("gadget events are not wired yet".to_owned())
    }
}
