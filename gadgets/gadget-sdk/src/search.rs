// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typed search for gadgets.
//!
//! Every action on an entry carries a *command*: a value of the
//! gadget's own `Command` type that says what running the action
//! does. The WIT carries commands as opaque strings; this module
//! encodes them to JSON on the way out and decodes them on the way
//! back, so the gadget only ever sees its own type:
//!
//! ```ignore
//! #[derive(Serialize, Deserialize)]
//! enum Command {
//!     Open(String),
//!     CopyUrl(String),
//! }
//!
//! impl Search for Bangs {
//!     type Command = Command;
//!
//!     fn search(query: String, _prefix: Option<String>) -> SearchResponse<Command> {
//!         SearchResponse::results(vec![
//!             ui::item("bangs-1", "DuckDuckGo")
//!                 .primary("Open in Browser", Command::Open(url.clone()))
//!                 .copy(Action::labeled("Copy URL", Command::CopyUrl(url)))
//!                 .scored(80),
//!         ])
//!     }
//!
//!     fn execute(command: Command) -> Result<Cmd<Never>, String> {
//!         match command {
//!             Command::Open(url) => { /* ... */ Ok(Cmd::dismiss()) }
//!             Command::CopyUrl(url) => { /* ... */ Ok(Cmd::dismiss()) }
//!         }
//!     }
//! }
//! ```
//!
//! Each field of [`Actions`] is a slot, and the slot alone decides
//! how the user runs the action: `primary` is Enter and a click,
//! `secondary` is Cmd+Enter, `copy` is Cmd+C, `reveal` is
//! Cmd+Shift+R, `delete` is Cmd+Backspace, `open_settings` is Cmd+,.

use serde::{Serialize, de::DeserializeOwned};
pub use torchsnap_gadget_ui::{Action, Actions, Slot};
use torchsnap_gadget_ui::{Cmd, Icon, Never, Scored, SearchResponse};

use crate::exports::torchsnap::gadget::search as wit;
use crate::torchsnap::gadget::types as wit_types;
use crate::wit_ui_types::Effect;
use crate::{EntryIcon, SearchGuest, data};

// =========================================================
// Icons
// =========================================================

impl From<Icon> for EntryIcon {
    fn from(icon: Icon) -> Self {
        match icon {
            Icon::HeroIcon(name) => EntryIcon::HeroIcon(name),
            Icon::DataUrl(data) => EntryIcon::DataUrl(data),
            Icon::AssetIcon(path) => EntryIcon::AssetIcon(path),
            Icon::Emoji(emoji) => EntryIcon::Emoji(emoji),
            Icon::AppIcon(identifier) => EntryIcon::AppIcon(identifier),
        }
    }
}

impl From<EntryIcon> for Icon {
    fn from(icon: EntryIcon) -> Self {
        match icon {
            EntryIcon::HeroIcon(name) => Icon::HeroIcon(name),
            EntryIcon::DataUrl(data) => Icon::DataUrl(data),
            EntryIcon::AssetIcon(path) => Icon::AssetIcon(path),
            EntryIcon::Emoji(emoji) => Icon::Emoji(emoji),
            EntryIcon::AppIcon(identifier) => Icon::AppIcon(identifier),
        }
    }
}

// =========================================================
// Entries and responses
// =========================================================

/// An entry for the host's fuzzy matching, returned by
/// [`Search::entries`].
#[derive(Debug, Clone)]
pub struct CatalogEntry<C> {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub keywords: Vec<String>,
    pub actions: Actions<C>,
}

/// A scored result as earlier SDK versions built it. Build rows with
/// `ui::item(..).scored(..)` instead; the conversion below keeps old
/// code compiling for one release.
#[deprecated(note = "build rows with `ui::item(key, title)...scored(score)`")]
#[derive(Debug, Clone)]
pub struct ScoredEntry<C> {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<EntryIcon>,
    pub score: u32,
    /// UTF-16 code unit offsets to highlight in the title.
    pub title_highlight_positions: Vec<u32>,
    /// UTF-16 code unit offsets to highlight in the subtitle.
    pub subtitle_highlight_positions: Vec<u32>,
    pub actions: Actions<C>,
}

#[allow(deprecated)]
impl<C> From<ScoredEntry<C>> for Scored<C> {
    fn from(entry: ScoredEntry<C>) -> Self {
        let Actions {
            primary,
            secondary,
            copy,
            reveal,
            delete,
            open_settings,
        } = entry.actions;
        let mut item = torchsnap_gadget_ui::ui::item(entry.id, entry.title.clone())
            .title_highlights(entry.title_highlight_positions)
            .subtitle_highlights(entry.subtitle_highlight_positions);
        if let Some(subtitle) = entry.subtitle {
            item = item.subtitle(subtitle);
        }
        if let Some(icon) = entry.icon {
            item = item.icon(icon.into());
        }
        // The launcher shows the entry's title for a primary or secondary
        // action without a label, so the row says the same.
        if let Some(action) = primary {
            let label = action.label.unwrap_or_else(|| entry.title.clone());
            item = item.primary(label, action.command);
        }
        if let Some(action) = secondary {
            let label = action.label.unwrap_or_else(|| entry.title.clone());
            item = item.secondary(label, action.command);
        }
        if let Some(action) = copy {
            item = item.copy(action);
        }
        if let Some(action) = reveal {
            item = item.reveal(action);
        }
        if let Some(action) = delete {
            item = item.delete(action);
        }
        if let Some(action) = open_settings {
            item = item.open_settings(action);
        }
        item.scored(entry.score)
    }
}

/// What an action answered in earlier SDK versions. Return a [`Cmd`]
/// instead; the conversion keeps old code compiling for one release.
#[deprecated(note = "return a `Cmd`: `Cmd::dismiss()`, `Cmd::open_settings()` or `Cmd::none()`")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostAction {
    Nothing,
    Dismiss,
    KeepOpen,
    OpenSettings,
}

#[allow(deprecated)]
impl<M> From<PostAction> for Cmd<M> {
    fn from(action: PostAction) -> Self {
        match action {
            PostAction::Nothing | PostAction::KeepOpen => Cmd::none(),
            PostAction::Dismiss => Cmd::dismiss(),
            PostAction::OpenSettings => Cmd::open_settings(),
        }
    }
}

// =========================================================
// The trait
// =========================================================

/// Typed search for a gadget.
///
/// A blanket impl provides the generated [`SearchGuest`] for every
/// type that implements `Search`.
/// Interim: this belongs to the API that `Gadget` replaces, and a later
/// step removes it. Write a `Gadget` and wire it with `define_gadget!`.
pub trait Search {
    /// What an action does. Encoded to JSON when entries leave the
    /// gadget and decoded when the user runs an action.
    type Command: Serialize + DeserializeOwned;

    /// Entries for the host's fuzzy matching. Called on every
    /// search without a prefix.
    fn entries() -> Vec<CatalogEntry<Self::Command>> {
        Vec::new()
    }

    /// Gadget-driven search, called on every query keystroke.
    fn search(query: String, matched_prefix: Option<String>) -> SearchResponse<Self::Command>;

    /// Run the command of the action the user triggered. The effects
    /// come back to the launcher the action was run in.
    fn execute(command: Self::Command) -> Result<Cmd<Never>, String>;
}

impl<T: Search> SearchGuest for T {
    fn entries() -> Vec<wit::CatalogEntry> {
        let (entries, errors) = encode_catalog_entries(T::entries());
        log_dropped_entries(&errors);
        entries
    }

    fn search(query: String, matched_prefix: Option<String>) -> wit::SearchResponse {
        let (response, errors) = encode_response(T::search(query, matched_prefix));
        log_dropped_entries(&errors);
        response
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        let command =
            data::decode::<T::Command>(&command).map_err(|e| format!("command decode: {e}"))?;
        T::execute(command).map(crate::effects::encode_cmd)
    }
}

pub(crate) fn log_dropped_entries(errors: &[String]) {
    for error in errors {
        crate::warn!(error = error; "dropped an entry whose command could not be encoded");
    }
}

// =========================================================
// Encoding
//
// Kept free of host calls so it can be tested on the host
// target. An entry whose command cannot be encoded is dropped as
// a whole: keeping it without that action could leave it without
// its primary action. The errors go back to the caller for
// logging.
// =========================================================

fn encode_action<C: Serialize>(action: Action<C>) -> Result<wit_types::Action, String> {
    Ok(wit_types::Action {
        label: action.label,
        command: data::encode(&action.command)?,
    })
}

fn encode_slot<C: Serialize>(
    action: Option<Action<C>>,
) -> Result<Option<wit_types::Action>, String> {
    action.map(encode_action).transpose()
}

fn encode_actions<C: Serialize>(actions: Actions<C>) -> Result<wit::EntryActions, String> {
    Ok(wit::EntryActions {
        primary: encode_slot(actions.primary)?,
        secondary: encode_slot(actions.secondary)?,
        copy: encode_slot(actions.copy)?,
        reveal: encode_slot(actions.reveal)?,
        delete: encode_slot(actions.delete)?,
        open_settings: encode_slot(actions.open_settings)?,
    })
}

fn encode_catalog_entry<C: Serialize>(entry: CatalogEntry<C>) -> Result<wit::CatalogEntry, String> {
    Ok(wit::CatalogEntry {
        actions: encode_actions(entry.actions)?,
        id: entry.id,
        title: entry.title,
        subtitle: entry.subtitle,
        icon: entry.icon,
        keywords: entry.keywords,
    })
}

/// Encode every entry, dropping the ones that fail.
fn encode_all<E, W>(
    entries: Vec<E>,
    encode: impl Fn(E) -> Result<W, String>,
) -> (Vec<W>, Vec<String>) {
    let mut encoded = Vec::with_capacity(entries.len());
    let mut errors = Vec::new();
    for entry in entries {
        match encode(entry) {
            Ok(entry) => encoded.push(entry),
            Err(error) => errors.push(error),
        }
    }
    (encoded, errors)
}

pub(crate) fn encode_catalog_entries<C: Serialize>(
    entries: Vec<CatalogEntry<C>>,
) -> (Vec<wit::CatalogEntry>, Vec<String>) {
    encode_all(entries, encode_catalog_entry)
}

/// A search response that takes no part: no rows, no inline view, no wake.
pub(crate) fn nothing() -> wit::SearchResponse {
    wit::SearchResponse {
        results: None,
        inline: None,
        props: Vec::new(),
    }
}

/// The two trees of an answer. A row or an inline view whose commands do
/// not encode is dropped whole and named in the errors: kept without that
/// action it could lose its primary action.
pub(crate) fn encode_response<C: Serialize>(
    response: SearchResponse<C>,
) -> (wit::SearchResponse, Vec<String>) {
    let mut errors = Vec::new();

    let results = response.results.map(|rows| {
        let encoded =
            torchsnap_gadget_ui::ui::encode_results(&rows, |command| data::encode(command));
        errors.extend(encoded.dropped.iter().map(|row| row.error.to_string()));
        crate::tree::to_wit(encoded.tree)
    });

    let inline = response.inline.and_then(|inline| {
        match inline.encode_with(|command| data::encode(command)) {
            Ok(tree) => Some(crate::tree::to_wit(tree)),
            Err(error) => {
                errors.push(error.to_string());
                None
            }
        }
    });

    (
        wit::SearchResponse {
            results,
            inline,
            props: Vec::new(),
        },
        errors,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serializer};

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

    use crate::torchsnap::gadget::tree as wit_tree;
    use torchsnap_gadget_ui::ui::{Caps, ValidItem, validate_results};
    use torchsnap_gadget_ui::wire::WireTree;

    /// The table a gadget sent, as the host reads it.
    fn wire_of(tree: &wit_tree::Tree) -> WireTree {
        crate::tree::from_wit(tree)
    }

    fn valid_items(response: &wit::SearchResponse) -> Vec<ValidItem<Icon>> {
        let tree = response.results.as_ref().expect("the answer has rows");
        validate_results(&wire_of(tree), &Caps::HOST)
            .expect("the rows pass the host's validator")
            .value
            .items
    }

    /// One row through the whole encoding, as the host receives it.
    fn encode_scored<C: Serialize>(scored: Scored<C>) -> Result<ValidItem<Icon>, String> {
        let (response, errors) = encode_response(SearchResponse::results(vec![scored]));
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

        let primary = encoded.actions.primary.clone().expect("primary kept");
        assert_eq!(primary.label.as_deref(), Some("Open"));
        assert_eq!(
            data::decode::<Command>(&primary.command),
            Ok(Command::Open("https://example.com".into()))
        );
        let copy = encoded.actions.copy.expect("copy kept");
        assert_eq!(copy.label, None);
        assert!(encoded.actions.secondary.is_none());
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
        assert_eq!(encoded.key, "a");
        assert_eq!(encoded.title, "Title a");
        assert_eq!(encoded.subtitle.as_deref(), Some("Sub"));
        assert_eq!(encoded.icon, Some(Icon::Emoji("x".into())));
        assert_eq!(encoded.score, 7);
        assert_eq!(encoded.title_highlights, vec![0]);
        assert_eq!(encoded.subtitle_highlights, vec![1, 2]);
    }

    #[test]
    fn catalog_entry_keeps_its_keywords() {
        let (entries, errors) = encode_catalog_entries(vec![CatalogEntry {
            id: "c".into(),
            title: "Quit".into(),
            subtitle: None,
            icon: None,
            keywords: vec!["exit".into()],
            actions: Actions::new().primary("Quit", Command::Open("quit".into())),
        }]);
        assert!(errors.is_empty());
        assert_eq!(entries[0].keywords, vec!["exit".to_string()]);
        assert!(entries[0].actions.primary.is_some());
    }

    #[test]
    fn entry_with_an_unencodable_command_is_dropped_and_reported() {
        let (response, errors) = encode_response(SearchResponse::results(vec![
            row("bad").copy(Action::new(Unencodable)).scored(1),
            row::<Unencodable>("good").scored(1),
        ]));

        let results = valid_items(&response);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].key, "good");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("cannot encode"), "{}", errors[0]);
    }

    #[test]
    fn a_response_without_results_encodes_to_nothing() {
        let (response, errors) = encode_response(SearchResponse::<Command>::nothing());
        assert!(response.results.is_none(), "no rows tree");
        assert!(response.inline.is_none(), "no inline tree");
        assert!(response.props.is_empty(), "no wake");
        assert!(errors.is_empty());
    }

    #[test]
    fn a_response_with_an_empty_list_encodes_to_empty_results() {
        let (response, errors) = encode_response(SearchResponse::<Command>::results(vec![]));
        let tree = response.results.expect("an empty list is still a tree");
        assert_eq!(tree.nodes.len(), 1);
        assert_eq!(tree.nodes[0].kind, "ts.results");
        assert!(valid_items_of(&tree).is_empty());
        assert!(response.inline.is_none());
        assert!(errors.is_empty());
    }

    // ---- The two trees --------------------------------------

    fn valid_items_of(tree: &wit_tree::Tree) -> Vec<ValidItem<Icon>> {
        validate_results(&wire_of(tree), &Caps::HOST)
            .expect("valid")
            .value
            .items
    }

    #[test]
    fn rows_travel_as_items_of_one_results_tree_in_order_with_their_scores() {
        let (response, _) = encode_response(SearchResponse::results(vec![
            row::<Command>("b").scored(5),
            row::<Command>("a").scored(9),
        ]));
        let tree = response.results.expect("rows");
        assert_eq!(tree.root, 0);
        assert_eq!(tree.nodes[0].kind, "ts.results");
        assert_eq!(tree.nodes[0].children, vec![1, 2]);
        let items = valid_items_of(&tree);
        let keys: Vec<(&str, u32)> = items.iter().map(|i| (i.key.as_str(), i.score)).collect();
        assert_eq!(keys, [("b", 5), ("a", 9)]);
    }

    #[test]
    fn an_inline_travels_as_its_own_tree_and_keeps_its_commands() {
        use torchsnap_gadget_ui::ui;
        let inline = ui::inline("result", "4", ui::content::value("4", "2+2"))
            .primary("Copy to Clipboard", Command::Copy("4".into()))
            .scored(1000);
        let (response, errors) =
            encode_response(SearchResponse::<Command>::nothing().with_inline(inline));
        assert!(errors.is_empty());
        assert!(response.results.is_none(), "no rows tree");
        let tree = response.inline.expect("an inline tree");
        let checked = ui::validate_inline(&wire_of(&tree), &Caps::HOST).expect("valid inline");
        assert_eq!(checked.value.key, "result");
        assert_eq!(checked.value.title, "4");
        assert_eq!(checked.value.score, 1000);
        let primary = checked.value.actions.primary.expect("primary");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert_eq!(
            data::decode::<Command>(&primary.command),
            Ok(Command::Copy("4".into()))
        );
    }

    #[test]
    fn an_inline_with_an_unencodable_command_is_dropped_and_the_rows_stay() {
        use torchsnap_gadget_ui::ui;
        let inline = ui::inline("k", "t", ui::text("x"))
            .primary("Go", Unencodable)
            .scored(1);
        let response =
            SearchResponse::results(vec![row::<Unencodable>("a").scored(1)]).with_inline(inline);
        let (encoded, errors) = encode_response(response);
        assert!(encoded.inline.is_none());
        assert_eq!(valid_items(&encoded).len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("cannot encode"), "{}", errors[0]);
    }

    // ---- Deprecated types ---------------------------------

    #[allow(deprecated)]
    #[test]
    fn an_old_scored_entry_converts_to_a_scored_row_with_the_same_content() {
        let old = ScoredEntry {
            id: "k".into(),
            title: "T".into(),
            subtitle: Some("Su".into()),
            icon: Some(EntryIcon::HeroIcon("globe-alt".into())),
            score: 42,
            title_highlight_positions: vec![0],
            subtitle_highlight_positions: vec![1],
            actions: Actions::new()
                .primary("Open", Command::Open("o".into()))
                .copy(Action::new(Command::Copy("c".into()))),
        };

        let scored: Scored<Command> = old.into();

        assert_eq!(scored.score, 42);
        let encoded = encode_scored(scored).expect("encodes");
        assert_eq!(encoded.key, "k");
        assert_eq!(encoded.subtitle.as_deref(), Some("Su"));
        assert_eq!(encoded.icon, Some(Icon::HeroIcon("globe-alt".into())));
        assert_eq!(encoded.subtitle_highlights, vec![1]);
        assert_eq!(
            encoded
                .actions
                .primary
                .clone()
                .expect("primary")
                .label
                .as_deref(),
            Some("Open")
        );
        assert!(encoded.actions.copy.is_some());
    }

    #[allow(deprecated)]
    #[test]
    fn an_old_primary_action_without_a_label_shows_the_title() {
        let old = ScoredEntry {
            id: "k".into(),
            title: "The Title".into(),
            subtitle: None,
            icon: None,
            score: 1,
            title_highlight_positions: vec![],
            subtitle_highlight_positions: vec![],
            actions: Actions {
                primary: Some(Action::new(Command::Open("o".into()))),
                secondary: Some(Action::new(Command::Open("s".into()))),
                ..Actions::new()
            },
        };

        let encoded = encode_scored(Scored::from(old)).expect("encodes");

        assert_eq!(
            encoded
                .actions
                .primary
                .clone()
                .expect("primary")
                .label
                .as_deref(),
            Some("The Title")
        );
        assert_eq!(
            encoded
                .actions
                .secondary
                .clone()
                .expect("secondary")
                .label
                .as_deref(),
            Some("The Title")
        );
    }

    #[allow(deprecated)]
    #[test]
    fn an_old_post_action_converts_to_the_command_of_the_same_meaning() {
        let cases = [
            (PostAction::Nothing, Cmd::<Never>::none()),
            (PostAction::KeepOpen, Cmd::none()),
            (PostAction::Dismiss, Cmd::dismiss()),
            (PostAction::OpenSettings, Cmd::open_settings()),
        ];
        for (old, expected) in cases {
            assert_eq!(Cmd::<Never>::from(old), expected);
        }
    }

    #[test]
    fn an_icon_survives_the_round_trip_through_the_generated_type() {
        for icon in [
            Icon::HeroIcon("a".into()),
            Icon::DataUrl("b".into()),
            Icon::AssetIcon("c".into()),
            Icon::Emoji("d".into()),
            Icon::AppIcon("e".into()),
        ] {
            assert_eq!(Icon::from(EntryIcon::from(icon.clone())), icon);
        }
    }

    // ---- Execute ------------------------------------------

    struct TestGadget;

    impl Search for TestGadget {
        type Command = Command;

        fn search(_: String, _: Option<String>) -> SearchResponse<Command> {
            SearchResponse::nothing()
        }

        fn execute(command: Command) -> Result<Cmd<Never>, String> {
            match command {
                Command::Open(_) => Ok(Cmd::dismiss()),
                Command::Copy(text) => Err(format!("refused {text}")),
            }
        }
    }

    #[test]
    fn execute_hands_the_decoded_command_to_the_gadget_and_returns_its_effects() {
        let command = data::encode(&Command::Open("x".into())).expect("encodes");
        let effects = <TestGadget as SearchGuest>::execute(command).expect("runs");
        assert!(matches!(effects.as_slice(), [Effect::Dismiss]));
    }

    #[test]
    fn execute_passes_the_gadget_error_through() {
        let command = data::encode(&Command::Copy("y".into())).expect("encodes");
        assert_eq!(
            <TestGadget as SearchGuest>::execute(command).err(),
            Some("refused y".to_string())
        );
    }

    #[test]
    fn undecodable_command_is_rejected_before_gadget_code_runs() {
        let error = <TestGadget as SearchGuest>::execute(r#"{"Unknown":1}"#.to_string())
            .expect_err("not a Command");
        assert!(error.starts_with("command decode:"), "{error}");
    }

    #[test]
    fn entries_default_to_none() {
        assert!(<TestGadget as Search>::entries().is_empty());
    }
}
