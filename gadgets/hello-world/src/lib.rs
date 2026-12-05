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
// - Query:   generates 50,000 petname entries when it starts
//            and fuzzy-matches them using nucleo-matcher
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

mod petnames;

/// The corpus is generated once, when the gadget starts, and searched on
/// every keystroke without a prefix.
struct HelloWorld {
    petnames: Vec<String>,
}

define_gadget!(HelloWorld);

/// What the gadget's actions do.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    /// The "Say Hello" catalog entry: log a greeting.
    Greet,
    /// Copy a petname to the clipboard.
    CopyName(String),
}

impl Gadget for HelloWorld {
    type Msg = Command;
    const PREFIXES: &'static [&'static str] = &["!"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        let op = logging::op("Generated petnames");
        let petnames = petnames::generate_petnames(50_000);
        op.field("count", petnames.len()).finish();
        Ok((HelloWorld { petnames }, Cmd::none()))
    }

    fn stop(self) {
        info!("Hello World gadget disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::Greet) => {
                info!("Hello from the WASM gadget");
                Cmd::dismiss()
            }
            GadgetEvent::Msg(Command::CopyName(name)) => match clipboard::write_text(&name) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        if query.is_empty() {
            return (SearchResponse::nothing(), Cmd::none());
        }

        // Behind the "!" prefix the gadget takes the query for itself
        // and answers with no rows, which exercises the host's
        // handling of an empty claimed query.
        if matched_prefix.is_some() {
            return (SearchResponse::results(vec![]), Cmd::none());
        }

        // Without a prefix, fuzzy-search the petname corpus.
        let results = petnames::fuzzy_search(query, &self.petnames);
        trace!(query = query, count = results.len(); "fuzzy search over the petnames");

        let response = if results.is_empty() {
            SearchResponse::nothing()
        } else {
            SearchResponse::results(results)
        };
        (response, Cmd::none())
    }

    fn catalog(&self) -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "greet".into(),
            title: "Say Hello".into(),
            subtitle: Some("Hello World WASM gadget".into()),
            icon: Some(EntryIcon::HeroIcon("hand-raised".into())),
            keywords: vec!["hello".into(), "greet".into(), "test".into()],
            actions: Actions::new().primary("Run", Command::Greet),
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use torchsnap_gadget_sdk::testing::{self, Fakes};

    fn started() -> testing::TestGadget<HelloWorld> {
        testing::start::<HelloWorld>().expect("hello-world starts")
    }

    #[test]
    fn start_generates_the_petnames_the_search_finds() {
        let mut gadget = started();
        let name = testing::with_gadget(&mut gadget, |hello| hello.petnames[0].clone());
        let (response, _) = testing::search(&gadget, &name);
        assert!(
            response.rows().iter().any(|row| row.item.key() == name),
            "the first petname is among the rows for itself"
        );
    }

    #[test]
    fn an_empty_query_takes_no_part_in_the_search() {
        let gadget = started();
        assert!(testing::search(&gadget, "").0.is_nothing());
    }

    #[test]
    fn behind_the_bang_prefix_the_gadget_answers_with_no_rows() {
        let gadget = started();
        let (response, _) = testing::search_with_prefix(&gadget, "!", "x");
        assert!(!response.is_nothing());
        assert!(response.rows().is_empty());
    }

    #[test]
    fn the_catalog_holds_the_greeting_entry() {
        let mut gadget = started();
        let entries = testing::with_gadget(&mut gadget, |hello| hello.catalog());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "greet");
        assert_eq!(
            entries[0].actions.primary,
            Some(Action::labeled("Run", Command::Greet))
        );
    }

    #[test]
    fn greeting_dismisses_the_launcher() {
        let mut gadget = started();
        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(Command::Greet));
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
    }

    #[test]
    fn copying_a_name_writes_it_to_the_clipboard_and_dismisses() {
        let mut gadget = started();
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyName("brave-otter".into())),
        );
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("brave-otter"));
    }

    #[test]
    fn a_failing_clipboard_shows_the_error_as_the_host_shows_a_failed_action() {
        let mut gadget = started();
        Fakes::current().fail_clipboard(true);
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::CopyName("brave-otter".into())),
        );
        match cmd.effects() {
            [Effect::ShowMessage(text)] => {
                assert!(text.starts_with("copy to clipboard: "), "{text}")
            }
            other => panic!("expected the failure message, got {other:?}"),
        }
        let errors = Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
            .count();
        assert_eq!(errors, 0, "the host records the failed action itself");
    }

    #[test]
    fn stopping_the_gadget_says_so_in_the_console() {
        let mut gadget = started();
        testing::restart(&mut gadget).expect("restarts");
        let messages: Vec<String> = Fakes::current()
            .take_logs()
            .into_iter()
            .map(|record| record.message)
            .collect();
        assert!(
            messages.iter().any(|m| m.contains("disabled")),
            "{messages:?}"
        );
    }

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
    fn a_query_without_a_match_finds_no_rows() {
        let names = vec!["brave-otter".to_string()];
        assert!(petnames::fuzzy_search("zzzzqq", &names).is_empty());
    }
}
