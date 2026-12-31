// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget contract
//
// The trait the host drives a gadget through, and the types
// around it. The bridge of `torchsnap-gadget-runtime`
// implements it for every gadget, and tests implement it for
// their fakes (ADR 123).
//
// Search asks a gadget for two things (ADR 8). `entries()` is
// a finite list that the host matches with `ui::Matcher`.
// `search()` gets the query and returns results that carry
// their scores, for a gadget that makes its answer from what
// the user types. A query that starts with one of the
// gadget's `search_prefixes()` goes to that gadget alone.
//
// Every action's command is an opaque string (ADR 6). The
// bridge passes the component's command strings through, and
// its `entries()` is the catalog the component published.
// `Gadget` is object-safe, so the host holds each gadget as an
// `Arc<dyn Gadget>`.
//
// `GadgetHost::register_with_caps` builds a gadget's
// capabilities and its links back to the host, and hands both
// to a factory, which constructs the gadget with them.
// =========================================================

use crate::host_api::gadget_status::HostNotes;
use crate::host_api::search_order::SearchOrder;
use std::sync::Arc;

use crate::host_api::commands::types::{ActionOutcome, CatalogEntry, GadgetResponse};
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

    /// The gadget's catalog reads differently now. Like [`Self::apply`], it
    /// may run on any thread and must not block.
    fn catalog_changed(&self);
}

// =========================================================
// HostLinks
// =========================================================

/// A gadget's links back to its host. A gadget gets them when it is built.
#[derive(Clone)]
pub struct HostLinks {
    /// Told when the gadget crashed.
    pub crash_hook: CrashHook,
    /// The host's notes about the gadget, which host code inside the
    /// gadget's runtime sets and clears. Their console is the gadget's.
    pub notes: HostNotes,
    /// Where the effects of the gadget's background calls go.
    pub effects: Arc<dyn GadgetEffectSink>,
}

/// Links that no host listens to, for tests.
#[cfg(any(test, feature = "test-support"))]
impl HostLinks {
    /// Links of the gadget `id`: the hook answers `false`, the sink drops
    /// everything and the notes go to a store of their own. The notes
    /// carry `console`, so a test that puts its own `notes` in place keeps
    /// the console with `links.notes.console().clone()`.
    pub fn unheard(id: &GadgetId, console: torchsnap_base::console::Log) -> Self {
        struct Unheard;
        impl GadgetEffectSink for Unheard {
            fn apply(
                &self,
                _: &GadgetId,
                _: Option<UserStamp>,
                _: Vec<torchsnap_gadget_ui::Effect>,
            ) {
            }

            fn catalog_changed(&self) {}
        }
        Self {
            crash_hook: Arc::new(|_, _| false),
            notes: HostNotes::new(id, Arc::default(), console.for_gadget(id.as_str())),
            effects: Arc::new(Unheard),
        }
    }
}

// =========================================================
// GadgetShortcut — global shortcut declaration
// =========================================================

/// A global keyboard shortcut that a gadget wants to register.
///
/// Fields are owned because a gadget declares its shortcuts in a
/// manifest read at run time.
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
/// error chain: what a gadget's `enable()` returned, or the root
/// cause of a guest trap. The chain around it keeps the host's
/// context for the log.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct GadgetMessage(pub String);

// =========================================================
// Gadget Trait
// =========================================================

/// A gadget as the host drives it.
///
/// ## Lifecycle
///
/// 1. The loader reads the gadget's `CapRequest`s from its manifest
/// 2. `register_with_caps()` builds the caps and the [`HostLinks`] and
///    calls the factory closure with them to construct the gadget
/// 3. `initialize_settings()` is called synchronously at startup
/// 4. `enable()` is called on a background thread if `enabled.<id>`
///    is `true` in the settings store
/// 5. `entries()` and `search()` answer the user's searches
/// 6. `execute()` is called with the triggered action's command
/// 7. `setting_changed()` is called whenever a key in
///    `gadgets.<id>.*` changes at runtime
/// 8. `disable()` is called when the user toggles the gadget off
///    or the app quits
pub trait Gadget: Send + Sync {
    fn id(&self) -> &GadgetId;

    fn initialize_settings(&self, settings: SettingsInit) -> SettingsInit {
        settings
    }

    /// Activate the gadget. Runs on a `spawn_blocking` thread at
    /// startup, and on the thread that delivers the settings change
    /// when the user turns the gadget on later.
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

    /// The entries the host matches against every query without a prefix.
    /// It is asked once per keystroke, so it answers from what the gadget
    /// holds and never waits on the gadget. A shared slice, so a gadget
    /// that keeps its catalog hands it out without copying it.
    fn entries(&self) -> Arc<[CatalogEntry]> {
        Arc::from([])
    }

    /// The answer to one query. `order` says where the call stands among the
    /// host's searches, so the bridge can skip a call a newer one overtook.
    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        None
    }

    /// Run the command of the action the user triggered. `stamp` stands for
    /// the key press, and the gadget's requests that the call starts
    /// inherit it.
    fn execute(&self, command: &str, stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome>;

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

    fn setting_changed(&self, _key: &str, _value: serde_json::Value) {}

    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        vec![]
    }

    /// The press of the gadget's shortcut `shortcut_id`. `stamp` stands for
    /// the press, and the gadget's requests that the call starts inherit it.
    fn handle_shortcut(
        &self,
        _shortcut_id: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }

    /// The prefixes the host routes to this gadget while it runs. A shared
    /// slice, because a gadget reports its own list when it starts and the
    /// list changes with its runs.
    fn search_prefixes(&self) -> std::sync::Arc<[String]> {
        std::sync::Arc::from([])
    }

    /// The views the gadget runs while it runs, each with the prefix that
    /// opens it. A gadget describes them when it starts.
    fn views(&self) -> std::sync::Arc<[torchsnap_gadget_ui::ViewInfo]> {
        std::sync::Arc::from([])
    }

    /// Where the launcher opens and drives the gadget's views while it
    /// runs; `None` for a gadget without views or one that does not run.
    fn view_sessions(&self) -> Option<std::sync::Arc<dyn crate::host_api::views::ViewSessions>> {
        None
    }

    /// The tree of the stats item `item` of the gadget's settings page, as
    /// the gadget wrote it; the host checks it as a display-only tree of
    /// primitives. A gadget whose page has such items answers them here.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        anyhow::bail!("the gadget has no statistics \"{item}\"")
    }

    /// Runs the action item `item` of the gadget's settings page, for the
    /// click `stamp` stands for. A gadget whose page has such items answers
    /// them here.
    fn settings_action(
        &self,
        item: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<SettingsActionReply> {
        anyhow::bail!("the gadget has no action \"{item}\"")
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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsActionReply {
    /// Why the action failed. The page shows it in red under the item
    /// until the action runs again.
    pub message: Option<String>,
}

#[cfg(test)]
#[path = "gadget_contract_tests.rs"]
mod tests;
