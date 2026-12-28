// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget contract
//
// The traits a gadget implements and the types around them. The
// built-in gadgets live in `torchsnap-builtin-gadgets`, the WASM
// bridge implements the same traits.
//
// Search covers both modes (ADR 0008):
//
// - Catalog gadgets override `entries()` to provide a finite
//   entry list that the host matches with `ui::Matcher`.
// - Query gadgets override `search()` (and optionally
//   `Gadget::search_prefixes()`) to receive the raw query and
//   return pre-scored results.
// - Hybrid gadgets override both — the host calls both paths
//   unconditionally.
//
// Search lives in two traits (ADR 6). `ErasedSearch` is what
// the host calls: every action's command is an opaque string.
// `Search` is what native gadgets implement, with their own
// command type; a blanket impl provides `ErasedSearch` by
// encoding commands to JSON. The WASM bridge implements
// `ErasedSearch` directly and passes the component's command
// strings through; its `entries()` is the catalog the component
// published. The app launcher, a native gadget with a large catalog
// that changes seldom, implements `ErasedSearch` directly too: it
// keeps its catalog encoded (`encode_catalog`) and hands out that
// slice instead of encoding the catalog again on every keystroke.
// `Gadget` has `ErasedSearch` as a supertrait, so the host keeps
// holding object-safe `Arc<dyn Gadget>`.
//
// Gadgets receive `Arc<ProvisionedCaps>` at construction
// via the factory-based registration API.
// =========================================================

use std::sync::Arc;

use anyhow::Context as _;
use serde::{Serialize, de::DeserializeOwned};

use crate::host_api::commands::types::{CatalogEntry, GadgetResponse, NativeOutcome, ScoredEntry};
pub use crate::host_api::user_stamp::UserStamp;
use torchsnap_base::settings::SettingsInit;
use torchsnap_gadget_manifest::GadgetId;

/// Called by a gadget that tore itself down after a crash, with the
/// one-line cause and the console operation of the call that trapped, when
/// it had one. The host writes its own crash records under that operation.
/// It answers whether the host turned the gadget off. It may run on any
/// thread and must not block.
pub type CrashHook =
    std::sync::Arc<dyn Fn(String, Option<torchsnap_base::console::OpId>) -> bool + Send + Sync>;

/// Where the host sends the effects of a gadget's background calls that it
/// honours (a `dismiss` after a finished request, say). `stamp` is the user
/// interaction the call descends from, when one is still recent. It may run
/// on any thread and must not block.
pub trait GadgetEffectSink: Send + Sync {
    fn apply(
        &self,
        gadget_id: &GadgetId,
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
///    or the app quits
pub trait Gadget: ErasedSearch {
    fn id(&self) -> &GadgetId;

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

    /// Whether the root search, which runs without a prefix, asks the
    /// gadget. A gadget that answers only through its prefixes and views
    /// returns `false`, so the host leaves it out of every keystroke. The
    /// default is `true`.
    fn answers_root_query(&self) -> bool {
        true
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
    fn set_host_notes(&self, _notes: crate::host_api::gadget_status::HostNotes) {}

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
    fn view_sessions(&self) -> Option<std::sync::Arc<dyn crate::host_api::views::ViewSessions>> {
        None
    }

    /// The views of a native gadget, which the host runs on a lane of
    /// their own while the gadget runs; `None` for a gadget without native
    /// views. Read once, when the host takes the gadget.
    fn ui(&self) -> Option<std::sync::Arc<dyn crate::host_api::views::ErasedUi>> {
        None
    }

    /// The tree of the stats item `item` of the gadget's settings page, as
    /// the gadget wrote it; the host checks it as a display-only tree of
    /// primitives. A gadget whose page has such items answers them here.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        anyhow::bail!("the gadget has no statistics \"{item}\"")
    }

    /// Runs the action item `item` of the gadget's settings page. A gadget
    /// whose page has such items answers them here.
    fn settings_action(&self, item: &str) -> anyhow::Result<SettingsActionReply> {
        anyhow::bail!("the gadget has no action \"{item}\"")
    }

    /// [`Gadget::settings_action`] for the click `stamp` stands for. Only a
    /// gadget whose calls need the stamp (a WASM gadget) reads it; the
    /// default ignores it.
    fn settings_action_stamped(
        &self,
        item: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<SettingsActionReply> {
        let _ = stamp;
        self.settings_action(item)
    }

    /// The page Settings draw for this gadget (ADR 15). Without one
    /// the gadget gets the generic header with its enable switch.
    fn settings_page(&self) -> Option<torchsnap_base::settings::page::SettingsPage> {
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
    pub lost_to: Option<GadgetId>,
    /// The view the prefix opens; `None` for a prefix behind which the
    /// gadget's `search` answers.
    pub view: Option<String>,
    /// What people call that view, when the gadget names it.
    pub view_title: Option<String>,
}

/// What an action item of a settings page reports.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct SettingsActionReply {
    /// Why the action failed. The page shows it in red under the item
    /// until the action runs again.
    pub message: Option<String>,
    /// What an action that worked found or did, such as the number of
    /// entries a rescan found. The page shows it under the item for a few
    /// seconds; a `message` beside it wins. Only native gadgets set it: the
    /// WASM bridge answers with `message` alone.
    #[serde(default)]
    pub notice: Option<String>,
}

// =========================================================
// Search Traits
// =========================================================

/// Search as the host calls it. Commands are opaque strings.
pub trait ErasedSearch: Send + Sync {
    /// The entries the host matches against every query without a prefix.
    /// It is asked once per keystroke, so it answers from what the gadget
    /// holds and never waits on the gadget. A shared slice, so a gadget
    /// that keeps its catalog hands it out without copying it.
    fn entries(&self) -> Arc<[CatalogEntry]> {
        Arc::from([])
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
        order: crate::host_api::entry_store::SearchOrder,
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
    fn entries(&self) -> Arc<[CatalogEntry]> {
        encode_catalog(Search::entries(self))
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

/// The catalog `entries` as the host matches it, every command encoded
/// to JSON. An entry whose command does not encode is dropped and logged.
pub fn encode_catalog<C: Serialize>(entries: Vec<CatalogEntry<C>>) -> Arc<[CatalogEntry]> {
    encode_all(entries, |entry| entry.try_map_commands(encode_command)).into()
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
#[path = "gadget_contract_search_tests.rs"]
mod search_tests;

#[cfg(test)]
#[path = "gadget_contract_settings_page_default_tests.rs"]
mod settings_page_default_tests;
