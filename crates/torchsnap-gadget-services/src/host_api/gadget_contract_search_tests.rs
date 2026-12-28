// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::host_api::commands::types::{Action, EntryActions, InlineAnswer};
use crate::host_api::entry_store::SearchOrder;
use crate::host_api::user_stamp::UserStamp;
use serde::{Deserialize, Serializer};
use std::sync::LazyLock;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::gid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    Open(String),
    Fail,
}

/// A command whose encoding always fails, like a map with
/// non-string keys would.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Unencodable;

impl Serialize for Unencodable {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("cannot encode"))
    }
}

fn entry<C>(id: &str, actions: EntryActions<C>) -> ScoredEntry<C> {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_string(),
        subtitle: None,
        icon: None,
        score: 1,
        title_positions: Utf16Positions::empty(),
        subtitle_positions: Utf16Positions::empty(),
        actions,
    }
}

struct TypedGadget;

impl Search for TypedGadget {
    type Command = Command;

    fn entries(&self) -> Vec<CatalogEntry<Command>> {
        vec![CatalogEntry {
            id: "quit".into(),
            title: "Quit".into(),
            subtitle: None,
            icon: None,
            keywords: vec!["exit".into()],
            actions: EntryActions::new().primary("Quit", Command::Open("quit".into())),
        }]
    }

    fn search(
        &self,
        query: &str,
        _: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse<Command>> {
        Some(GadgetResponse::Results(vec![entry(
            query,
            EntryActions {
                copy: Some(Action::unlabeled(Command::Open(query.into()))),
                ..EntryActions::new()
            },
        )]))
    }

    fn execute(
        &self,
        command: Command,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        match command {
            Command::Open(_) => Ok(NativeOutcome::dismiss()),
            Command::Fail => anyhow::bail!("refused"),
        }
    }
}

struct BrokenGadget;

impl Search for BrokenGadget {
    type Command = Unencodable;

    fn search(
        &self,
        _: &str,
        _: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse<Unencodable>> {
        Some(GadgetResponse::Results(vec![
            entry(
                "bad",
                EntryActions {
                    copy: Some(Action::unlabeled(Unencodable)),
                    ..EntryActions::new()
                },
            ),
            entry("good", EntryActions::new()),
        ]))
    }

    fn execute(&self, _: Unencodable, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

struct PlainGadget;

impl Gadget for PlainGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("plain"));
        &ID
    }
}

impl Search for PlainGadget {
    type Command = Command;

    fn execute(&self, _: Command, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

#[test]
fn gadget_has_no_settings_page_unless_it_declares_one() {
    assert_eq!(PlainGadget.settings_page(), None);
}

#[test]
fn a_gadget_without_shortcuts_answers_a_press_with_no_outcome() {
    assert_eq!(
        PlainGadget.handle_shortcut("open", None).expect("answers"),
        NativeOutcome::none()
    );
    assert_eq!(
        PlainGadget.handle_shortcut("open", None).expect("answers"),
        NativeOutcome::none()
    );
}

#[test]
fn cutting_the_calls_of_a_gadget_that_keeps_no_calls_changes_nothing() {
    PlainGadget.abort_calls();
    assert!(PlainGadget.enable().is_ok(), "the gadget keeps working");
}

#[test]
fn an_inline_answer_keeps_its_offer_and_encodes_the_commands_of_its_rows() {
    let rows = vec![entry(
        "row",
        EntryActions {
            copy: Some(Action::unlabeled(Command::Open("row".into()))),
            ..EntryActions::new()
        },
    )];
    let GadgetResponse::WithInline { inline, results } =
        encode_response(GadgetResponse::WithInline {
            inline: InlineAnswer::Refused("too wide".into()),
            results: Some(rows),
        })
    else {
        panic!("an inline answer stays one");
    };
    assert_eq!(inline, InlineAnswer::Refused("too wide".into()));
    let results = results.expect("the rows are kept");
    let copy = results[0].actions.copy.as_ref().expect("copy kept");
    assert_eq!(
        serde_json::from_str::<Command>(&copy.command).expect("decodes"),
        Command::Open("row".into())
    );
}

#[test]
fn an_inline_answer_that_takes_no_part_in_the_list_keeps_having_no_rows() {
    let GadgetResponse::WithInline { inline, results } =
        encode_response(GadgetResponse::<Command>::WithInline {
            inline: InlineAnswer::None,
            results: None,
        })
    else {
        panic!("an inline answer stays one");
    };
    assert_eq!(inline, InlineAnswer::None);
    assert!(results.is_none());
}

#[test]
fn an_inline_answer_drops_the_rows_whose_command_does_not_encode() {
    let GadgetResponse::WithInline { results, .. } = encode_response(GadgetResponse::WithInline {
        inline: InlineAnswer::None,
        results: Some(vec![
            entry(
                "bad",
                EntryActions {
                    copy: Some(Action::unlabeled(Unencodable)),
                    ..EntryActions::new()
                },
            ),
            entry("good", EntryActions::new()),
        ]),
    }) else {
        panic!("an inline answer stays one");
    };
    let ids: Vec<ItemId> = results.expect("rows").into_iter().map(|e| e.id).collect();
    assert_eq!(ids, ["good"]);
}

#[test]
fn catalog_commands_are_encoded_as_json() {
    let entries = ErasedSearch::entries(&TypedGadget);
    let primary = entries[0].actions.primary.as_ref().expect("primary kept");
    assert_eq!(primary.label.as_deref(), Some("Quit"));
    assert_eq!(
        serde_json::from_str::<Command>(&primary.command).expect("decodes"),
        Command::Open("quit".into())
    );
    assert_eq!(entries[0].keywords, vec!["exit".to_string()]);
}

#[test]
fn a_catalog_drops_the_entries_whose_command_does_not_encode() {
    let catalog_entry = |id: &str, actions| CatalogEntry {
        id: ItemId::new(id),
        title: id.to_owned(),
        subtitle: None,
        icon: None,
        keywords: Vec::new(),
        actions,
    };
    let catalog = encode_catalog(vec![
        catalog_entry("bad", EntryActions::new().primary("Run", Unencodable)),
        catalog_entry("good", EntryActions::new()),
    ]);
    let ids: Vec<&str> = catalog.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["good"]);
}

#[test]
fn a_gadget_without_a_catalog_lists_no_entries() {
    assert!(ErasedSearch::entries(&PlainGadget).is_empty());
}

#[test]
fn search_results_encode_the_commands_of_their_actions() {
    let Some(GadgetResponse::Results(results)) =
        ErasedSearch::search(&TypedGadget, "abc", None, SearchOrder::of_a_first_search())
    else {
        panic!("results stay results");
    };
    let copy = results[0].actions.copy.as_ref().expect("copy kept");
    assert_eq!(
        serde_json::from_str::<Command>(&copy.command).expect("decodes"),
        Command::Open("abc".into())
    );
}

#[test]
fn entry_with_an_unencodable_command_is_dropped() {
    let Some(GadgetResponse::Results(results)) =
        ErasedSearch::search(&BrokenGadget, "", None, SearchOrder::of_a_first_search())
    else {
        panic!("results stay results");
    };
    let ids: Vec<&str> = results.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["good"]);
}

#[test]
fn execute_decodes_the_command_for_the_gadget() {
    let command = serde_json::to_string(&Command::Open("x".into())).expect("encodes");
    let outcome = ErasedSearch::execute(&TypedGadget, &command, None).expect("runs");
    assert_eq!(outcome, NativeOutcome::dismiss());
}

#[test]
fn execute_passes_the_gadget_error_through() {
    let command = serde_json::to_string(&Command::Fail).expect("encodes");
    let error = ErasedSearch::execute(&TypedGadget, &command, None).expect_err("refused");
    assert_eq!(error.to_string(), "refused");
}

#[test]
fn undecodable_command_is_rejected_before_gadget_code_runs() {
    let error =
        ErasedSearch::execute(&TypedGadget, "{\"Other\":1}", None).expect_err("not a Command");
    assert_eq!(error.to_string(), "command decode");
    assert!(
        format!("{error:#}").starts_with("command decode: "),
        "{error:#}"
    );
    assert!(
        torchsnap_base::error::find_source::<serde_json::Error>(error.as_ref()).is_some(),
        "{error:#}"
    );
}

#[test]
fn a_gadget_message_is_its_text_and_an_error_in_a_chain() {
    let message = GadgetMessage("the key is missing".into());
    assert_eq!(message.to_string(), "the key is missing");

    let chain = anyhow::Error::new(message).context("enable the gadget");
    let found = torchsnap_base::error::find_source::<GadgetMessage>(chain.as_ref())
        .expect("the message is in the chain");
    assert_eq!(found.0, "the key is missing");
}
