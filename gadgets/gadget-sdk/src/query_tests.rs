// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde::{Deserialize, Serializer};
use torchsnap_gadget_ui::Scored;
use torchsnap_gadget_ui_host::model;
use torchsnap_ui_kit::{Action, Icon};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    Open(String),
    Copy(String),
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

/// The start of a row the way a gadget builds it.
fn row<C>(id: &str) -> torchsnap_gadget_ui::ui::Item<C> {
    torchsnap_gadget_ui::ui::item(id, format!("Title {id}")).title_highlights(vec![0])
}

use torchsnap_gadget_ui::wire::TreeJson;
use torchsnap_gadget_ui_host::model::{Caps, ValidItem, validate_results};

/// The tree a gadget sent, as the host reads it.
fn wire_of(tree: &str) -> TreeJson {
    crate::tree::from_wit(tree)
}

/// The JSON a gadget sent, parsed for comparing.
fn written(tree: &str) -> serde_json::Value {
    serde_json::from_str(tree).expect("the SDK sends JSON")
}

fn valid_items(response: &wit::QueryResponse) -> Vec<ValidItem<Icon>> {
    let tree = response.results.as_ref().expect("the answer has rows");
    validate_results(&wire_of(tree), &Caps::HOST)
        .expect("the rows pass the host's validator")
        .value
        .into_items()
}

/// One row through the whole encoding, as the host receives it.
fn encode_scored<C: Serialize>(scored: Scored<C>) -> Result<ValidItem<Icon>, String> {
    let (response, errors) = encode_response(QueryResponse::results(vec![scored]));
    if let Some(error) = errors.into_iter().next() {
        return Err(error);
    }
    Ok(valid_items(&response).remove(0))
}

// ---- Encoding -----------------------------------------

#[test]
fn commands_are_encoded_as_json_and_decode_back() {
    let encoded = encode_scored(
        row("a")
            .primary("Open", Command::Open("https://example.com".into()))
            .copy(Action::new(Command::Copy("https://example.com".into())))
            .scored(7),
    )
    .expect("encodes");

    let primary = encoded.actions().primary.clone().expect("primary kept");
    assert_eq!(primary.label.as_deref(), Some("Open"));
    assert_eq!(
        data::decode::<Command>(&primary.command),
        Ok(Command::Open("https://example.com".into()))
    );
    let copy = encoded.actions().copy.clone().expect("copy kept");
    assert_eq!(copy.label, None);
    assert!(encoded.actions().secondary.is_none());
}

#[test]
fn the_key_of_a_row_becomes_the_id_of_the_entry_with_all_its_fields() {
    let encoded = encode_scored(
        row::<Command>("a")
            .subtitle("Sub")
            .icon(Icon::Emoji("x".into()))
            .subtitle_highlights(vec![1, 2])
            .scored(7),
    )
    .expect("encodes");
    assert_eq!(encoded.key(), "a");
    assert_eq!(encoded.title(), "Title a");
    assert_eq!(encoded.subtitle(), Some("Sub"));
    assert_eq!(encoded.icon(), Some(&Icon::Emoji("x".into())));
    assert_eq!(encoded.score(), 7);
    assert_eq!(encoded.title_highlights(), [0]);
    assert_eq!(encoded.subtitle_highlights(), [1, 2]);
}

#[test]
fn entry_with_an_unencodable_command_is_dropped_and_reported() {
    let (response, errors) = encode_response(QueryResponse::results(vec![
        row("bad").copy(Action::new(Unencodable)).scored(1),
        row::<Unencodable>("good").scored(1),
    ]));

    let results = valid_items(&response);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].key(), "good");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("cannot encode"), "{}", errors[0]);
}

#[test]
fn a_response_without_results_encodes_to_nothing() {
    let (response, errors) = encode_response(QueryResponse::<Command>::nothing());
    assert!(response.results.is_none(), "no rows tree");
    assert!(response.inline.is_none(), "no inline tree");
    assert!(response.props.is_empty(), "no wake");
    assert!(errors.is_empty());
}

#[test]
fn a_response_with_an_empty_list_encodes_to_empty_results() {
    let (response, errors) = encode_response(QueryResponse::<Command>::results(vec![]));
    let tree = response.results.expect("an empty list is still a tree");
    assert!(
        written(&tree)["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    assert!(valid_items_of(&tree).is_empty());
    assert!(response.inline.is_none());
    assert!(errors.is_empty());
}

// ---- The two trees --------------------------------------

fn valid_items_of(tree: &str) -> Vec<ValidItem<Icon>> {
    validate_results(&wire_of(tree), &Caps::HOST)
        .expect("valid")
        .value
        .into_items()
}

#[test]
fn rows_travel_as_items_of_one_results_tree_in_order_with_their_scores() {
    let (response, _) = encode_response(QueryResponse::results(vec![
        row::<Command>("b").scored(5),
        row::<Command>("a").scored(9),
    ]));
    let tree = response.results.expect("rows");
    assert_eq!(written(&tree)["items"].as_array().expect("items").len(), 2);
    let items = valid_items_of(&tree);
    let keys: Vec<(&str, u32)> = items.iter().map(|i| (i.key(), i.score())).collect();
    assert_eq!(keys, [("b", 5), ("a", 9)]);
}

#[test]
fn an_inline_travels_as_its_own_tree_and_keeps_its_commands() {
    use torchsnap_gadget_ui::ui;
    let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
        .primary("Copy to Clipboard", Command::Copy("4".into()))
        .scored(1000);
    let (response, errors) =
        encode_response(QueryResponse::<Command>::nothing().with_inline(inline));
    assert!(errors.is_empty());
    assert!(response.results.is_none(), "no rows tree");
    let tree = response.inline.expect("an inline tree");
    let checked = model::validate_inline(&wire_of(&tree), &Caps::HOST).expect("valid inline");
    assert_eq!(checked.value.key(), "result");
    assert_eq!(checked.value.title(), "4");
    assert_eq!(checked.value.score(), 1000);
    let primary = checked.value.actions().primary.clone().expect("primary");
    assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
    assert_eq!(
        data::decode::<Command>(&primary.command),
        Ok(Command::Copy("4".into()))
    );
}

#[test]
fn an_inline_counts_the_pictures_it_sent_or_named_by_key_which_a_search_cannot_carry() {
    use torchsnap_gadget_ui::ui;
    let pictures = ui::vstack()
        .child(ui::image(ui::ImageRef::asset("a.png"), ui::Alt::text("a")))
        .child(ui::image(
            ui::ImageRef::bytes("b", vec![1u8, 2]),
            ui::Alt::text("b"),
        ))
        .child(ui::image(ui::ImageRef::key("c"), ui::Alt::text("c")));
    let inline = ui::inline::<Command>("k", "t", pictures);
    assert_eq!(unsent_pictures(&inline), 2);
    let package_only = ui::inline::<Command>(
        "k",
        "t",
        ui::image(ui::ImageRef::asset("a.png"), ui::Alt::text("a")),
    );
    assert_eq!(unsent_pictures(&package_only), 0);
}

#[test]
fn an_inline_with_an_unencodable_command_is_dropped_and_the_rows_stay() {
    use torchsnap_gadget_ui::ui;
    let inline = ui::inline("k", "t", ui::text("x"))
        .primary("Go", Unencodable)
        .scored(1);
    let response =
        QueryResponse::results(vec![row::<Unencodable>("a").scored(1)]).with_inline(inline);
    let (encoded, errors) = encode_response(response);
    assert!(encoded.inline.is_none());
    assert_eq!(valid_items(&encoded).len(), 1);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("cannot encode"), "{}", errors[0]);
}
