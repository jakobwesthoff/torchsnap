// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Hello World Gadget
//
// Validates the end-to-end WASM gadget pipeline with the
// catalog, a search and a view:
//
// - Catalog: returns a single "Say Hello" entry
// - Query:   generates 50,000 petname entries when it starts
//            and fuzzy-matches them using nucleo-matcher
// - View:    `!` opens the echo view, which shows what is typed
//            after it and copies it
// =========================================================

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

mod petnames;

/// The corpus is generated once, when the gadget starts, and searched on
/// every keystroke without a prefix.
struct HelloWorld {
    petnames: Vec<String>,
}

define_gadget!(HelloWorld, views: [EchoView]);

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
        // `!` belongs to the echo view, so a search only ever runs
        // without a prefix.
        if query.is_empty() || matched_prefix.is_some() {
            return (SearchResponse::nothing(), Cmd::none());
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

    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item("greet", "Say Hello")
                .subtitle("Hello World WASM gadget")
                .icon(Icon::HeroIcon("hand-raised".into()))
                .keywords(["hello", "greet", "test"])
                .primary("Run", Command::Greet),
        ]
    }
}

// =========================================================
// The echo view, behind `!`
// =========================================================

/// Shows what is typed after `!` and copies it.
struct EchoView {
    query: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum EchoMsg {
    Copy(String),
}

impl View for EchoView {
    const NAME: &'static str = "echo";
    const PREFIX: Option<&'static str> = Some("!");

    type Context = HelloWorld;
    type Msg = EchoMsg;

    fn open(_: &HelloWorld, request: OpenRequest) -> Result<(Self, Cmd<EchoMsg>), String> {
        Ok((
            EchoView {
                query: request.query,
            },
            Cmd::none(),
        ))
    }

    fn update(&mut self, _: &HelloWorld, event: Event<EchoMsg>) -> Cmd<EchoMsg> {
        match event {
            Event::Query(query) => {
                self.query = query;
                Cmd::none()
            }
            Event::Msg(EchoMsg::Copy(text)) => match clipboard::write_text(&text) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<EchoMsg> {
        let typed = self.query.trim();
        // Until something is typed the echo says what to do and has
        // nothing to copy.
        let echo = if typed.is_empty() {
            ui::inline(
                "echo",
                "Type something after !",
                ui::text("Type something after !"),
            )
        } else {
            ui::inline("echo", typed, ui::text(typed))
                .primary("Copy", EchoMsg::Copy(typed.to_owned()))
        };
        ui::vstack()
            .child(ui::text("Hello from WASM gadget!").title())
            .child(echo)
            .into()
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
    fn the_bang_prefix_belongs_to_the_echo_view_and_no_search_runs_behind_it() {
        assert!(<HelloWorld as Gadget>::PREFIXES.is_empty());
        let views = <HelloWorld as torchsnap_gadget_sdk::GadgetViews>::views();
        assert_eq!(views.len(), 1);
        assert_eq!(
            (views[0].name.as_str(), views[0].prefix.as_deref()),
            ("echo", Some("!"))
        );
        let gadget = started();
        assert!(
            testing::search_with_prefix(&gadget, "!", "x")
                .0
                .is_nothing()
        );
    }

    #[test]
    fn the_echo_view_shows_the_typed_text_and_copies_it() {
        let gadget = started();
        let mut echo =
            testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("the view opens");
        let _ = echo.query("hi there");

        assert_eq!(
            echo.outline(),
            ["option \"hi there\" 1 of 1"],
            "the echo is the one stop"
        );
        let cmd = echo.run_slot("echo", Slot::Primary);
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("hi there"));
    }

    #[test]
    fn the_echo_view_greets_above_the_echo() {
        let gadget = started();
        let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("x")).expect("opens");
        let header: Vec<String> = echo
            .tree()
            .header()
            .iter()
            .flat_map(testing::content_text)
            .collect();
        assert_eq!(header, ["Hello from WASM gadget!"]);
    }

    #[test]
    fn an_empty_query_shows_the_hint_without_actions() {
        let gadget = started();
        let echo = testing::open::<EchoView>(&gadget, OpenRequest::new("")).expect("opens");
        let inline = echo.tree().inline().expect("the echo");
        assert_eq!(inline.title(), "Type something after !");
        assert!(inline.actions().primary.is_none());
    }

    #[test]
    fn the_manifest_asks_for_no_inline_view() {
        assert!(!include_str!("../manifest.toml").contains("inline-view"));
    }

    #[test]
    fn the_catalog_holds_the_greeting_entry() {
        let gadget = started();
        let entries = testing::catalog(&gadget);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key(), "greet");
        assert_eq!(entries[0].title_text(), "Say Hello");
        assert_eq!(
            entries[0].actions().primary,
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
