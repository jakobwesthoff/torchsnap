// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget System
//
// Search covers both modes (ADR 0012):
//
// - Catalog gadgets override `entries()` to provide a finite
//   entry list that the host filters with nucleo.
// - Query gadgets override `search()` (and optionally
//   `Gadget::search_prefixes()`) to receive the raw query and
//   return pre-scored results.
// - Hybrid gadgets override both — the host calls both paths
//   unconditionally.
//
// Search lives in two traits (ADR 55). `ErasedSearch` is what
// the host calls: every action's command is an opaque string.
// `Search` is what native gadgets implement, with their own
// command type; a blanket impl provides `ErasedSearch` by
// encoding commands to JSON. The WASM bridge implements
// `ErasedSearch` directly and passes the component's command
// strings through; its `entries()` is the catalog the component
// published. `Gadget` has `ErasedSearch` as a supertrait,
// so the host keeps holding object-safe `Arc<dyn Gadget>`.
//
// Gadgets receive `Arc<ProvisionedCaps>` at construction
// via the factory-based registration API.
// =========================================================

pub mod app_launcher;
pub mod clipboard;
pub mod commands;
pub mod system_commands;
pub mod system_preferences;

use anyhow::Context as _;
use serde::{Serialize, de::DeserializeOwned};

use crate::commands::types::{CatalogEntry, GadgetResponse, NativeOutcome, ScoredEntry};
use crate::settings::SettingsInit;

/// Called by a gadget that tore itself down after a crash, with the
/// one-line cause. It answers whether the host turned the gadget off. It
/// may run on any thread and must not block.
pub type CrashHook = std::sync::Arc<dyn Fn(String) -> bool + Send + Sync>;

/// A user interaction with the launcher (a key press, a typed character, a
/// shortcut), numbered by the app. A call a gadget runs for the user carries
/// its stamp, and so do the requests that call starts, until
/// [`UserStamp::LIFETIME`] after the interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserStamp {
    pub value: u64,
    pub user_event_at: std::time::Instant,
}

impl UserStamp {
    /// How long an interaction lends its stamp to the requests it caused:
    /// the longest a gadget's command may run, so any request's result can
    /// still `show-message` or `dismiss`. The launcher acts on those only
    /// while it is shown and no later interaction happened, which keeps a
    /// late one from reaching a launcher the user went on in. The window is
    /// for those two effects only; a check that an opener or clipboard call
    /// answers a user action needs a short window of its own.
    pub const LIFETIME: std::time::Duration = std::time::Duration::from_secs(30 * 60);

    pub fn is_alive(&self, now: std::time::Instant) -> bool {
        now.saturating_duration_since(self.user_event_at) <= Self::LIFETIME
    }
}

/// Where the host sends the effects of a gadget's background calls that it
/// honours (a `dismiss` after a finished request, say). `stamp` is the user
/// interaction the call descends from, when one is still recent. It may run
/// on any thread and must not block.
pub trait GadgetEffectSink: Send + Sync {
    fn apply(
        &self,
        gadget_id: &str,
        stamp: Option<UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    );
}

// =========================================================
// GadgetMetadata: how Settings presents a native gadget
// =========================================================

/// The label, description and icon Settings show for a native gadget.
/// Each native gadget module has a `metadata()` function; the commands
/// and system-commands gadgets have none because they are internal and
/// always on, so Settings never lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GadgetMetadata {
    /// The gadget's `Gadget::id`.
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// An Iconify name, such as `heroicons:cog-8-tooth`.
    pub icon: &'static str,
}

/// The labels of the native gadgets: the ones Settings lists, and the
/// commands gadgets it does not. A WASM gadget may not take one as its
/// display name.
pub fn native_gadget_labels() -> [&'static str; 5] {
    [
        app_launcher::metadata().label,
        clipboard::metadata().label,
        system_preferences::metadata().label,
        commands::LABEL,
        system_commands::LABEL,
    ]
}

// =========================================================
// GadgetShortcut — global shortcut declaration
// =========================================================

/// A global keyboard shortcut that a gadget wants to register.
///
/// Fields are owned because a WASM gadget declares its shortcuts in
/// a manifest read at run time.
pub struct GadgetShortcut {
    pub id: String,
    /// Human-readable shortcut name. Settings shows it when another
    /// shortcut collides with this one.
    pub label: String,
    pub default_shortcut: String,
    /// Key below `gadgets.<id>.` that stores the user's combo.
    pub settings_key: String,
}

// =========================================================
// GadgetMessage — a failure in the gadget's own words
// =========================================================

/// The text Settings show for a gadget's failure, carried in an
/// error chain: what a WASM gadget's `enable()` returned, or the root
/// cause of a guest trap. The chain around it keeps the host's
/// context for the log.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct GadgetMessage(pub String);

// =========================================================
// Gadget Trait
// =========================================================

/// Unified gadget trait for both catalog and query gadgets.
///
/// ## Capability provisioning
///
/// Gadgets receive `Arc<ProvisionedCaps>` at construction via
/// the factory-based registration API. Capabilities are plain
/// fields on the gadget struct — no `OnceLock`, no `Option`.
///
/// ## Lifecycle
///
/// 1. Host calls `cap_requests()` (inherent method) and builds caps
/// 2. Host calls the factory closure with caps to construct the gadget
/// 3. Host calls `register_with_caps()` to register the gadget
/// 4. `initialize_settings()` is called synchronously at startup
/// 5. `enable()` is called on a background thread if `enabled.<id>`
///    is `true` in the settings store
/// 6. `entries()` / `search()` (from [`ErasedSearch`]) are called
///    on every search keystroke
/// 7. `execute()` is called with the triggered action's command
/// 8. `setting_changed()` is called whenever a key in
///    `gadgets.<id>.*` changes at runtime
/// 9. `disable()` is called when the user toggles the gadget off
///    or during `RunEvent::Exit`
pub trait Gadget: ErasedSearch {
    fn id(&self) -> &str;

    fn initialize_settings(&self, settings: SettingsInit) -> SettingsInit {
        settings
    }

    /// Activate the gadget. Runs on a `spawn_blocking` thread at
    /// startup, and on the thread that delivers the settings change
    /// when the user turns the gadget on later. Caps are available as
    /// plain fields on `self`.
    ///
    /// Returning `Err` deactivates the gadget: no further calls are
    /// dispatched and its shortcuts are not registered. The host keeps
    /// the error, and Settings show it under the gadget's switch, as a
    /// [`GadgetMessage`] in the chain says it or else as the whole
    /// chain. The stored `enabled.<id>` setting stays on; the Retry
    /// button in Settings calls `enable()` again.
    fn enable(&self) -> anyhow::Result<()> {
        Ok(())
    }

    fn disable(&self) {}

    /// The app is quitting: stop taking new work. Called for every gadget
    /// before any `disable_by`, so all of them wind down while the first
    /// one is waited for. The default does nothing.
    fn begin_shutdown(&self) {}

    /// `disable()` that gives a call still running until `deadline` to
    /// finish, and cuts it then. The default is a plain `disable()`.
    fn disable_by(&self, deadline: std::time::Instant) {
        let _ = deadline;
        self.disable();
    }

    /// The quit deadline passed: cut the calls that still run, without
    /// waiting for them. Called for every gadget at the same moment, so the
    /// waits for the cut overlap. A gadget with no call running must keep
    /// working, as its `disable_by` still has to run. The default does
    /// nothing.
    fn abort_calls(&self) {}

    /// The switch went off while `enable()` still runs: cut the start so
    /// the pending `disable` does not wait for it. Called before the
    /// change waits for the slot's lifecycle lock. The default does
    /// nothing.
    fn abort_start(&self) {}

    /// Whether the gadget may answer a search with an inline view. The
    /// host waits for these gadgets alone before it tells the launcher
    /// that no view comes, so a gadget that answers with one returns
    /// `true`. The default is `false`.
    fn may_offer_inline(&self) -> bool {
        false
    }

    /// Whether `disable()` does anything. The host waits for a gadget's
    /// `enable()` still in flight at quit so that `disable()` runs after
    /// it, and skips that wait for a gadget with nothing to disable.
    /// Return `false` only when `disable()` is the default no-op above;
    /// a gadget that overrides `disable()` keeps the default `true`.
    fn has_disable(&self) -> bool {
        true
    }

    /// Receive the hook the host calls, with a one-line cause, when the
    /// gadget crashes and tears itself down (a WASM component whose call
    /// trapped). Only a gadget that can crash on its own keeps the hook;
    /// the default drops it.
    fn set_crash_hook(&self, _hook: CrashHook) {}

    /// Receive the handle for the host's notes about the gadget, which
    /// host code inside the gadget's runtime sets and clears. Only a gadget
    /// whose runtime has such notes keeps it; the default drops it.
    fn set_host_notes(&self, _notes: crate::gadget_status::HostNotes) {}

    /// Receive the sink for the effects of the gadget's background calls.
    /// Only a gadget with background calls keeps it; the default drops it.
    fn set_effect_sink(&self, _sink: std::sync::Arc<dyn GadgetEffectSink>) {}

    fn setting_changed(&self, _key: &str, _value: serde_json::Value) {}

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![]
    }

    fn handle_shortcut(&self, _shortcut_id: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }

    /// [`Gadget::handle_shortcut`] for the press `stamp` stands for. Only a
    /// gadget whose background calls need the stamp (a WASM gadget) reads
    /// it; the default ignores it.
    fn handle_shortcut_stamped(
        &self,
        shortcut_id: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let _ = stamp;
        self.handle_shortcut(shortcut_id)
    }

    /// The prefixes the host routes to this gadget while it runs. A shared
    /// slice, because a WASM gadget reports its own list when it starts and
    /// the list changes with its runs.
    fn search_prefixes(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::from([])
    }

    /// The views the gadget runs while it runs, each with the prefix that
    /// opens it. A WASM gadget describes them when it starts.
    fn views(&self) -> std::sync::Arc<[torchsnap_gadget_ui::ViewInfo]> {
        std::sync::Arc::from([])
    }

    /// Where the launcher opens and drives the gadget's views while it
    /// runs; `None` for a gadget without views or one that does not run.
    fn view_sessions(&self) -> Option<std::sync::Arc<dyn crate::views::ViewSessions>> {
        None
    }

    /// The views of a native gadget, which the host runs on a lane of
    /// their own while the gadget runs; `None` for a gadget without native
    /// views. Read once, when the host takes the gadget.
    fn ui(&self) -> Option<std::sync::Arc<dyn crate::views::ErasedUi>> {
        None
    }

    /// The rows of the stats item `item` of the gadget's settings page. A
    /// gadget whose page has such items answers them here.
    fn stats(&self, item: &str) -> anyhow::Result<Vec<StatLine>> {
        anyhow::bail!("the gadget has no statistics \"{item}\"")
    }

    /// Runs the action item `item` of the gadget's settings page. A gadget
    /// whose page has such items answers them here.
    fn settings_action(&self, item: &str) -> anyhow::Result<SettingsActionReply> {
        anyhow::bail!("the gadget has no action \"{item}\"")
    }

    /// The page Settings draw for this gadget (ADR 77). Without one
    /// the gadget gets the generic header with its enable switch.
    fn settings_page(&self) -> Option<crate::settings::page::SettingsPage> {
        None
    }
}

/// A prefix a gadget claims, as its Settings page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixClaim {
    pub prefix: String,
    /// The id of the gadget that owns the prefix instead, when this
    /// gadget lost it: a bundled gadget wins over another, and between
    /// equals the one that started first.
    pub lost_to: Option<String>,
    /// The view the prefix opens; `None` for a prefix behind which the
    /// gadget's `search` answers.
    pub view: Option<String>,
    /// What people call that view, when the gadget names it.
    pub view_title: Option<String>,
}

/// One row of a stats item on a gadget's settings page.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct StatLine {
    pub label: String,
    pub value: String,
}

/// What an action item of a settings page reports. `message` is the text a
/// gadget wants the user to read, which is a failure for every action
/// there is.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct SettingsActionReply {
    pub message: Option<String>,
}

// =========================================================
// Search Traits
// =========================================================

/// Search as the host calls it. Commands are opaque strings.
pub trait ErasedSearch: Send + Sync {
    /// The entries the host matches against every query without a prefix.
    /// It is asked once per keystroke, so it answers from what the gadget
    /// holds and never waits on the gadget.
    fn entries(&self) -> Vec<CatalogEntry> {
        vec![]
    }

    fn search(&self, _query: &str, _matched_prefix: Option<&str>) -> Option<GadgetResponse> {
        None
    }

    /// [`ErasedSearch::search`] as the host calls it, with where the call
    /// stands among its searches. Only a gadget that may skip a call a
    /// newer one overtook (a WASM gadget) reads `order`; the default
    /// ignores it.
    fn search_ordered(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
        order: crate::entry_store::SearchOrder,
    ) -> Option<GadgetResponse> {
        let _ = order;
        self.search(query, matched_prefix)
    }

    /// Run the command of the action the user triggered.
    fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome>;

    /// [`ErasedSearch::execute`] for the key press `stamp` stands for. Only
    /// a gadget whose background calls need the stamp (a WASM gadget)
    /// reads it; the default ignores it.
    fn execute_stamped(
        &self,
        command: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let _ = stamp;
        self.execute(command)
    }
}

/// Search for native gadgets, typed by the gadget's command.
pub trait Search: Send + Sync {
    /// What an action does. Encoded to JSON when entries reach the
    /// host and decoded when the user runs an action.
    type Command: Serialize + DeserializeOwned;

    fn entries(&self) -> Vec<CatalogEntry<Self::Command>> {
        vec![]
    }

    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
    ) -> Option<GadgetResponse<Self::Command>> {
        None
    }

    fn execute(&self, command: Self::Command) -> anyhow::Result<NativeOutcome>;
}

impl<T: Search> ErasedSearch for T {
    fn entries(&self) -> Vec<CatalogEntry> {
        encode_all(Search::entries(self), |entry| {
            entry.try_map_commands(encode_command)
        })
    }

    fn search(&self, query: &str, matched_prefix: Option<&str>) -> Option<GadgetResponse> {
        Search::search(self, query, matched_prefix).map(encode_response)
    }

    fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
        let command = serde_json::from_str::<T::Command>(command).context("command decode")?;
        Search::execute(self, command)
    }
}

fn encode_command<C: Serialize>(command: C) -> Result<String, serde_json::Error> {
    serde_json::to_string(&command)
}

/// Encode every entry, dropping and logging the ones whose command
/// does not encode. Dropping the whole entry instead of the one
/// action keeps an entry from losing its primary action.
fn encode_all<E, W>(entries: Vec<E>, encode: impl Fn(E) -> Result<W, serde_json::Error>) -> Vec<W> {
    entries
        .into_iter()
        .filter_map(|entry| match encode(entry) {
            Ok(entry) => Some(entry),
            Err(e) => {
                log::warn!("dropped an entry whose command could not be encoded: {e}");
                None
            }
        })
        .collect()
}

fn encode_scored<C: Serialize>(entries: Vec<ScoredEntry<C>>) -> Vec<ScoredEntry> {
    encode_all(entries, |entry| entry.try_map_commands(encode_command))
}

fn encode_response<C: Serialize>(response: GadgetResponse<C>) -> GadgetResponse {
    match response {
        GadgetResponse::Results(results) => GadgetResponse::Results(encode_scored(results)),
        GadgetResponse::WithInline { inline, results } => GadgetResponse::WithInline {
            inline,
            results: results.map(encode_scored),
        },
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::commands::types::{Action, EntryActions, InlineAnswer};
    use crate::unicode::Utf16Positions;
    use serde::{Deserialize, Serializer};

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
            id: id.to_string(),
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

        fn search(&self, query: &str, _: Option<&str>) -> Option<GadgetResponse<Command>> {
            Some(GadgetResponse::Results(vec![entry(
                query,
                EntryActions {
                    copy: Some(Action::unlabeled(Command::Open(query.into()))),
                    ..EntryActions::new()
                },
            )]))
        }

        fn execute(&self, command: Command) -> anyhow::Result<NativeOutcome> {
            match command {
                Command::Open(_) => Ok(NativeOutcome::dismiss()),
                Command::Fail => anyhow::bail!("refused"),
            }
        }
    }

    struct BrokenGadget;

    impl Search for BrokenGadget {
        type Command = Unencodable;

        fn search(&self, _: &str, _: Option<&str>) -> Option<GadgetResponse<Unencodable>> {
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

        fn execute(&self, _: Unencodable) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    struct PlainGadget;

    impl Gadget for PlainGadget {
        fn id(&self) -> &str {
            "plain"
        }
    }

    impl Search for PlainGadget {
        type Command = Command;

        fn execute(&self, _: Command) -> anyhow::Result<NativeOutcome> {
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
            PlainGadget.handle_shortcut("open").expect("answers"),
            NativeOutcome::none()
        );
        assert_eq!(
            PlainGadget
                .handle_shortcut_stamped("open", None)
                .expect("answers"),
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
        let GadgetResponse::WithInline { results, .. } =
            encode_response(GadgetResponse::WithInline {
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
            })
        else {
            panic!("an inline answer stays one");
        };
        let ids: Vec<String> = results.expect("rows").into_iter().map(|e| e.id).collect();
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
    fn search_results_encode_the_commands_of_their_actions() {
        let Some(GadgetResponse::Results(results)) =
            ErasedSearch::search(&TypedGadget, "abc", None)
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
        let Some(GadgetResponse::Results(results)) = ErasedSearch::search(&BrokenGadget, "", None)
        else {
            panic!("results stay results");
        };
        let ids: Vec<&str> = results.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["good"]);
    }

    #[test]
    fn execute_decodes_the_command_for_the_gadget() {
        let command = serde_json::to_string(&Command::Open("x".into())).expect("encodes");
        let outcome = ErasedSearch::execute(&TypedGadget, &command).expect("runs");
        assert_eq!(outcome, NativeOutcome::dismiss());
    }

    #[test]
    fn execute_passes_the_gadget_error_through() {
        let command = serde_json::to_string(&Command::Fail).expect("encodes");
        let error = ErasedSearch::execute(&TypedGadget, &command).expect_err("refused");
        assert_eq!(error.to_string(), "refused");
    }

    #[test]
    fn undecodable_command_is_rejected_before_gadget_code_runs() {
        let error =
            ErasedSearch::execute(&TypedGadget, "{\"Other\":1}").expect_err("not a Command");
        assert_eq!(error.to_string(), "command decode");
        assert!(
            format!("{error:#}").starts_with("command decode: "),
            "{error:#}"
        );
        assert!(
            crate::error::find_source::<serde_json::Error>(error.as_ref()).is_some(),
            "{error:#}"
        );
    }

    #[test]
    fn a_gadget_message_is_its_text_and_an_error_in_a_chain() {
        let message = GadgetMessage("the key is missing".into());
        assert_eq!(message.to_string(), "the key is missing");

        let chain = anyhow::Error::new(message).context("enable the gadget");
        let found = crate::error::find_source::<GadgetMessage>(chain.as_ref())
            .expect("the message is in the chain");
        assert_eq!(found.0, "the key is missing");
    }
}

#[cfg(test)]
mod settings_page_default_tests {
    use super::*;

    /// A gadget without a settings page of its own.
    struct PlainGadget;

    impl ErasedSearch for PlainGadget {
        fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for PlainGadget {
        fn id(&self) -> &str {
            "plain-gadget"
        }
    }

    #[test]
    fn a_gadget_without_page_items_answers_each_item_with_an_error_naming_it() {
        let stats = PlainGadget.stats("stats").expect_err("no statistics");
        assert_eq!(
            format!("{stats:#}"),
            "the gadget has no statistics \"stats\""
        );
        let action = PlainGadget.settings_action("clear").expect_err("no action");
        assert_eq!(format!("{action:#}"), "the gadget has no action \"clear\"");
    }
}

#[cfg(test)]
mod stamp_tests {
    use super::UserStamp;
    use std::time::{Duration, Instant};

    /// A request a gadget starts for a key press may run up to a command's
    /// 30 minutes and still report in a launcher nobody touched since.
    #[test]
    fn a_stamp_lives_30_minutes() {
        let pressed = Instant::now();
        let stamp = UserStamp {
            value: 1,
            user_event_at: pressed,
        };

        assert!(stamp.is_alive(pressed + Duration::from_secs(30 * 60)));
        assert!(!stamp.is_alive(pressed + Duration::from_secs(30 * 60) + Duration::from_millis(1)));
    }
}
