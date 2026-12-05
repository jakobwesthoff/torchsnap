// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget as one value.
//!
//! A gadget implements [`Gadget`] on the type that holds its state.
//! [`Gadget::start`] builds the value, the SDK keeps it for as long as
//! the host has the gadget enabled and hands it to every call, and
//! [`Gadget::stop`] takes it back. Nothing about the gadget lives in a
//! `thread_local!`.
//!
//! ```ignore
//! use torchsnap_gadget_sdk::prelude::*;
//!
//! struct Pomodoro {
//!     minutes: u32,
//! }
//!
//! #[derive(Serialize, Deserialize)]
//! enum Msg {
//!     Start,
//! }
//!
//! impl Gadget for Pomodoro {
//!     type Msg = Msg;
//!
//!     fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
//!         let minutes = settings::get_or("minutes", 25);
//!         Ok((Pomodoro { minutes }, Cmd::none()))
//!     }
//!
//!     fn query(&self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
//!         let row = ui::item("start", format!("Focus for {} minutes", self.minutes))
//!             .primary("Start", Msg::Start)
//!             .scored(500);
//!         (QueryResponse::results(vec![row]), Cmd::none())
//!     }
//! }
//!
//! define_gadget!(Pomodoro);
//! ```
//!
//! A gadget writes nothing for what it does not use: every method but
//! `start` has a default.

use serde::{Serialize, de::DeserializeOwned};
use torchsnap_gadget_ui::{Cmd, QueryResponse, Sub, ui};

use crate::settings_page::StatsReply;

/// A WASM gadget's state and its gadget-wide behaviour.
pub trait Gadget: Sized + 'static {
    /// What actions on results carry. The SDK encodes a message to JSON
    /// when a row leaves the gadget and decodes it when the user runs
    /// the action.
    type Msg: Serialize + DeserializeOwned + 'static;

    /// Prefixes behind which `query` answers; the matching prefix is
    /// passed in the request. The SDK reports them to the host through
    /// `query.describe`. A bundled
    /// gadget's prefixes also stand in `gadgets/bundled.toml`, which the
    /// host reads before the gadget runs, and the gadget's tests fail when
    /// the two differ.
    const PREFIXES: &'static [&'static str] = &[];

    /// The host enabled the gadget. Answers at once. `Err` keeps the
    /// gadget off and shows the text in Settings.
    ///
    /// The tasks of the returned [`Cmd`] start at once. Of its effects
    /// only `rerun_query`, `report_problem` and `clear_problem` reach
    /// the host, with the first call after the start; no launcher is open
    /// when a gadget starts, so the others are dropped with a warn record.
    fn start(ctx: StartContext) -> Result<(Self, Cmd<Self::Msg>), String>;

    /// The host disables the gadget.
    fn stop(self) {}

    /// Everything gadget-wide that is not a query, see [`GadgetEvent`].
    ///
    /// The effects of the answer are honoured for an action on a result
    /// (`GadgetEvent::Msg`) and for a shortcut. A setting change, a
    /// scheduled task and the message of a timer can ask for
    /// `rerun_query`, `report_problem` and `clear_problem` only. The message of a task
    /// can also `dismiss` and `show_message` while the user action that
    /// started the task is recent.
    ///
    /// A settings page `action` item (`GadgetEvent::SettingsAction`) takes
    /// five effects. `Cmd::show_message(text)` is the action's failure: the
    /// page shows the text as the item's error. A blank text gives the
    /// error "The settings action failed", and when the answer holds
    /// several messages the first counts. `Cmd::rerun_query()`,
    /// `Cmd::report_problem(text)` and `Cmd::clear_problem()` reach the
    /// host as they do from any call. `Cmd::open_settings()` does nothing,
    /// since the user is in Settings already. Every other effect is dropped
    /// with a warn record. An action that succeeds returns `Cmd::none()`.
    fn update(&mut self, _event: GadgetEvent<Self::Msg>) -> Cmd<Self::Msg> {
        Cmd::none()
    }

    /// What the gadget listens to: the whole list, asked for after every
    /// call. A timer that stays in the list keeps its phase, one that
    /// leaves the list stops. The message of a timer reaches `update` as
    /// `GadgetEvent::Msg`.
    fn subscriptions(&self) -> Sub<Self::Msg> {
        Sub::none()
    }

    /// Every keystroke without a prefix, and behind one of `PREFIXES`.
    /// Answers from the state at once. The host honours no effect from
    /// here.
    fn query(&self, _request: &QueryRequest) -> (QueryResponse<Self::Msg>, Cmd<Self::Msg>) {
        (QueryResponse::nothing(), Cmd::none())
    }

    /// Rows for a settings page `stats` item, by the item's `id`
    /// in the manifest. `Err` shows as the item's error. The
    /// default answers every item with an error; a gadget answers the
    /// items it declares and returns an error for the rest.
    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        StatsReply::unknown_item(&request.item)
    }

    /// The gadget's always-on entries: the host matches them against
    /// every query without a prefix itself, without calling the gadget.
    ///
    /// The SDK asks for the list after `start` and at the end of every
    /// call that ran `update`, and publishes it to the host when it
    /// differs from the list it published last. The list is a function of
    /// the gadget's value as `update` leaves it: a list that reads state a
    /// `search` changes, a setting read through `settings_host` or the
    /// clock is not published again by itself. Keep such state in the
    /// value and change it in `update`. A list that depends on the query
    /// belongs in `search`.
    ///
    /// The host scores each entry against the query itself, so a score
    /// and highlights set on an entry are ignored. It keeps at most 512
    /// entries and refuses a list over 2 000 nodes or 2 MiB of text, in
    /// which case the entries it had stay. A new list shows from the next
    /// keystroke: `Cmd::rerun_query` asks `query` again and does not
    /// match the catalog again.
    fn catalog(&self) -> Vec<ui::Item<Self::Msg>> {
        Vec::new()
    }

    /// What the host did with the list the SDK just published, when it
    /// refused the list or cut it. The default writes a warn record. The
    /// SDK passes an outcome only when it differs from the one it passed
    /// last, so a catalog the host keeps refusing does not report itself
    /// with every call.
    fn catalog_published(&mut self, outcome: &CatalogOutcome) {
        if !outcome.accepted {
            let reason = outcome.reason.as_deref().unwrap_or("no reason given");
            crate::warn!("The host refused the catalog and keeps the entries it had: {reason}");
        } else if outcome.cut > 0 {
            crate::warn!(
                cut = u64::from(outcome.cut);
                "The host cut {} entries of the catalog past its limit",
                outcome.cut
            );
        }
    }
}

/// What the host did with the catalog the SDK published for the gadget.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogOutcome {
    /// The host took the catalog. When it did not, the entries it held
    /// before stay and the SDK sends the same list again after the next
    /// call that may have changed it.
    pub accepted: bool,
    /// How many entries past the host's cap it cut.
    pub cut: u32,
    /// Why the host refused the catalog.
    pub reason: Option<String>,
}

impl CatalogOutcome {
    pub(crate) fn from_wit(outcome: crate::wit_catalog::PublishOutcome) -> Self {
        Self {
            accepted: outcome.accepted,
            cut: outcome.cut,
            reason: outcome.reason,
        }
    }
}

/// What the host asks of [`Gadget::query`]: the query as typed and, when
/// it came behind one of the gadget's prefixes, that prefix.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryRequest {
    pub query: String,
    pub matched_prefix: Option<String>,
}

impl QueryRequest {
    /// A query without a prefix, for tests.
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            matched_prefix: None,
        }
    }

    /// The same query behind `prefix`.
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.matched_prefix = Some(prefix.into());
        self
    }

    /// The request as the host sent it. Its `props` are room for what
    /// later versions add, and this SDK reads none.
    pub(crate) fn from_wit(request: crate::wit_query::QueryRequest) -> Self {
        Self {
            query: request.query,
            matched_prefix: request.matched_prefix,
        }
    }
}

/// What the host asks of [`Gadget::stats`]: the `id` of the settings page
/// `stats` item.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsRequest {
    pub item: String,
}

impl StatsRequest {
    /// A request for the item `item`, for tests.
    pub fn new(item: impl Into<String>) -> Self {
        Self { item: item.into() }
    }

    pub(crate) fn from_wit(request: crate::wit_gadget_events::StatsRequest) -> Self {
        Self { item: request.item }
    }
}

/// What reaches [`Gadget::update`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum GadgetEvent<M> {
    /// An action the user ran on one of the gadget's results.
    Msg(M),
    /// A settings page `action` item ran: its `id` from the
    /// manifest.
    SettingsAction(String),
    /// One of the gadget's settings changed. `key` is relative to the
    /// gadget's namespace.
    SettingChanged {
        key: String,
        value: serde_json::Value,
    },
    /// A global shortcut from the manifest's `[shortcuts]` was pressed.
    Shortcut(String),
    /// A schedule from the manifest's `[schedules.<id>]` is due.
    Scheduled(String),
}

/// What the host tells a gadget when it starts it. Empty so far; a
/// later host adds fields.
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct StartContext {}

impl StartContext {
    pub(crate) fn new() -> Self {
        Self {}
    }
}
