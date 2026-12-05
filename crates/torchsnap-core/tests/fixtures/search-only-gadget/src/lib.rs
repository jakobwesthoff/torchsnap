// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A component that exports `lifecycle` and `search` and answers a search
// for `ping` with one row, so a test sees the export was called.

wit_bindgen::generate!({
    path: ["../../../../../gadgets/gadget-sdk/wit", "wit/world.wit"],
    world: "test:search-only/search-only",
    generate_all,
});

use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::search::{
    CatalogEntry, EntryActions, Guest as SearchGuest, ScoredEntry, SearchResponse,
};
use torchsnap::gadget::ui_types::Effect;

struct SearchOnly;

export!(SearchOnly);

impl LifecycleGuest for SearchOnly {
    fn enable() -> Result<(), String> {
        Ok(())
    }

    fn disable() {}
}

impl SearchGuest for SearchOnly {
    fn entries() -> Vec<CatalogEntry> {
        Vec::new()
    }

    fn search(query: String, _matched_prefix: Option<String>) -> SearchResponse {
        if query != "ping" {
            return SearchResponse::Nothing;
        }
        SearchResponse::Results(vec![ScoredEntry {
            id: "pong".to_string(),
            title: "Pong".to_string(),
            subtitle: None,
            icon: None,
            score: 50,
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
        }])
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        match command.as_str() {
            "dismiss" => Ok(vec![Effect::Dismiss]),
            other => Err(format!("unknown command {other}")),
        }
    }
}
