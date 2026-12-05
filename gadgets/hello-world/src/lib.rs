// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Hello World Gadget
//
// Validates the end-to-end WASM gadget pipeline with both
// catalog and query search modes:
//
// - Catalog: returns a single "Say Hello" entry
// - Query:   generates 50,000 petname entries on enable()
//            and fuzzy-matches them using nucleo-matcher
// =========================================================

use std::cell::RefCell;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

mod petnames;

struct HelloWorld;
define_legacy_gadget!(HelloWorld);

// =========================================================
// Petname Storage
//
// WASM is single-threaded, so RefCell is safe. The entries
// are generated once in enable() and read in search().
// =========================================================

thread_local! {
    static PETNAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

impl Lifecycle for HelloWorld {
    fn enable() -> Result<(), String> {
        let op = logging::op("Generated petnames");
        let names = petnames::generate_petnames(50_000);
        op.field("count", names.len()).finish();
        PETNAMES.with(|cell| *cell.borrow_mut() = names);
        Ok(())
    }

    fn disable() {
        PETNAMES.with(|cell| cell.borrow_mut().clear());
        info!("Hello World gadget disabled");
    }
}

/// What the gadget's actions do.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    /// The "Say Hello" catalog entry: log a greeting.
    Greet,
    /// Copy a petname to the clipboard.
    CopyName(String),
}

impl Search for HelloWorld {
    type Command = Command;

    fn entries() -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "greet".into(),
            title: "Say Hello".into(),
            subtitle: Some("Hello World WASM gadget".into()),
            icon: Some(EntryIcon::HeroIcon("hand-raised".into())),
            keywords: vec!["hello".into(), "greet".into(), "test".into()],
            actions: Actions::new().primary("Run", Command::Greet),
        }]
    }

    fn search(query: String, matched_prefix: Option<String>) -> SearchResponse<Command> {
        if query.is_empty() {
            return SearchResponse::nothing();
        }

        // Behind the "!" prefix the gadget takes the query for itself
        // and answers with no rows, which exercises the host's
        // handling of an empty claimed query.
        if matched_prefix.is_some() {
            return SearchResponse::results(vec![]);
        }

        // Without a prefix, fuzzy-search the petname corpus.
        let results = PETNAMES.with(|cell| {
            let names = cell.borrow();
            petnames::fuzzy_search(&query, &names)
        });

        trace!(query = query, count = results.len(); "fuzzy search over the petnames");

        if results.is_empty() {
            SearchResponse::nothing()
        } else {
            SearchResponse::results(results)
        }
    }

    fn execute(command: Command) -> Result<Cmd<Never>, String> {
        match command {
            Command::Greet => {
                info!("Hello from the WASM gadget");
            }
            Command::CopyName(name) => {
                clipboard::write_text(&name).map_err(|e| format!("copy to clipboard: {e}"))?;
            }
        }
        Ok(Cmd::dismiss())
    }
}

// Hello-world receives no messages and declares no
// scheduled tasks in its manifest; the SDK no-op macros
// satisfy the mandatory WIT exports without hand-rolled
// stubs. Any misrouted call surfaces as a clear error in
// host logs.
impl_noop_messaging!(HelloWorld);
impl_noop_tasks!(HelloWorld);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn petname_copies_on_enter_and_on_cmd_c() {
        let names = vec!["brave-otter".to_string()];
        let results = petnames::fuzzy_search("otter", &names);
        let actions = results[0].item.actions();
        assert_eq!(
            actions.primary,
            Some(Action::labeled(
                "Copy",
                Command::CopyName("brave-otter".into())
            ))
        );
        assert_eq!(
            actions.copy,
            Some(Action::new(Command::CopyName("brave-otter".into())))
        );
    }

    #[test]
    fn fuzzy_search_rows_describe_the_petname() {
        let names = vec!["brave-otter".to_string(), "calm-heron".to_string()];
        let results = petnames::fuzzy_search("otter", &names);
        assert_eq!(results.len(), 1);
        let item = &results[0].item;
        assert_eq!(item.key(), "brave-otter");
        assert_eq!(item.title_text(), "brave-otter");
        assert_eq!(item.subtitle_text(), Some("Petname (WASM fuzzy search)"));
        assert_eq!(item.icon_ref(), Some(&Icon::Emoji("🐾".into())));
        assert_eq!(item.title_highlight_offsets(), &[6, 7, 8, 9, 10]);
    }

    #[test]
    fn an_empty_query_takes_no_part() {
        assert!(
            <HelloWorld as Search>::search(String::new(), None)
                .results
                .is_none()
        );
    }

    #[test]
    fn the_bang_prefix_claims_the_query_with_no_rows() {
        let response = <HelloWorld as Search>::search("x".into(), Some("!".into()));
        assert_eq!(response.results, Some(vec![]));
    }

    #[test]
    fn a_query_without_a_match_finds_no_rows() {
        let names = vec!["brave-otter".to_string()];
        assert!(petnames::fuzzy_search("zzzzqq", &names).is_empty());
    }
}
