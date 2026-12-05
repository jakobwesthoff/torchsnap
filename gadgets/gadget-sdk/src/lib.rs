// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! # Torchsnap Gadget SDK
//!
//! This crate owns the `wit_bindgen::generate!` invocation for
//! the Torchsnap gadget world so that downstream gadget crates
//! don't each pay for rebuilding identical bindings. A gadget
//! author writes:
//!
//! ```ignore
//! use torchsnap_gadget_sdk::prelude::*;
//!
//! struct MyGadget;
//! impl Gadget for MyGadget { /* start, search, update */ }
//!
//! torchsnap_gadget_sdk::define_gadget!(MyGadget);
//! ```
//!
//! ## Cross-crate macro mechanics
//!
//! The `wit_bindgen::generate!` macro emits an `export!` macro
//! alongside the trait bindings. Two options are non-default
//! here:
//!
//! - `pub_export_macro: true` — emits `#[macro_export]` and a
//!   `pub use` re-export so downstream crates can reach the
//!   macro through `torchsnap_gadget_sdk::export!`.
//! - `default_bindings_module: "::torchsnap_gadget_sdk"` — sets
//!   the absolute path baked into the generated macro's
//!   recursive self-call. Without this, the recursive call
//!   resolves against the *caller's* crate root and fails to
//!   find the host bindings module.
//!
//! Both come from the same upstream concern: wit-bindgen's
//! default mode assumes the bindings and the `export!` live in
//! the same crate.

wit_bindgen::generate!({
    path: "wit",
    world: "gadget",
    // The host services live in the dependency package `torchsnap:host`.
    generate_all,
    // No function uses the `types` interface any more, but its
    // `EntryIcon` stays public until the step that removes `types`.
    generate_unused_types: true,
    pub_export_macro: true,
    default_bindings_module: "::torchsnap_gadget_sdk",
});

#[doc(hidden)]
pub mod adapter;
pub mod cache;
mod catalog;
pub mod command;
mod data;
mod effects;
mod executor;
mod gadget;
pub mod http;
pub mod lifecycle;
pub mod logging;
pub mod messaging;
pub mod runtime;
pub mod search;
pub mod settings;
pub mod settings_page;
pub mod sql_storage;
pub mod time;
mod tree;
pub mod website_metadata;

#[cfg(feature = "testing")]
pub mod testing;

// =========================================================
// Flat trait re-exports
//
// The `wit_bindgen`-generated traits live under
// `exports::torchsnap::gadget::<iface>::Guest`, which makes
// gadget `lib.rs` files drown in `use exports::...` lines. We
// re-export them flatly so gadgets only need a single
// `use torchsnap_gadget_sdk::prelude::*;`.
// =========================================================
pub use exports::torchsnap::gadget::gadget_events as wit_gadget_events;
pub use exports::torchsnap::gadget::gadget_events::Guest as GadgetEventsGuest;
pub use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
pub use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
pub use exports::torchsnap::gadget::search::Guest as SearchGuest;
pub use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
pub use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
pub use exports::torchsnap::gadget::tasks::Guest as TasksGuest;

// =========================================================
// Search types
//
// The result rows, the actions on them and what a gadget answers to
// a search or an action come from the model crate, which the host
// shares. The generated `EntryIcon` of the `types` interface stays for
// the gadgets and helpers that still name an icon by it.
// =========================================================
pub use executor::RequestError;
pub use exports::torchsnap::gadget::search as wit_search;
pub use gadget::{Gadget, GadgetEvent, StartContext};
pub use lifecycle::Lifecycle;
#[allow(deprecated)]
pub use search::{PostAction, ScoredEntry, Search};
pub use settings_page::StatsReply;
pub use torchsnap::gadget::types::EntryIcon;
pub use torchsnap::gadget::ui_types as wit_ui_types;
pub use torchsnap_gadget_ui::{
    Action, Actions, Cmd, Effect, Icon, Never, Scored, SearchResponse, Slot, Sub, ViewRequest, ui,
};

// =========================================================
// Host import re-exports
//
// The generated import modules live deep under
// `torchsnap::gadget::<iface>`; flat aliases shorten gadget
// call sites and keep the SDK as the single point of contact
// between gadget code and the WIT boundary.
//
// `settings_host` is renamed to avoid shadowing the SDK's
// higher-level `settings` helper module. The same applies to
// `logging_host`.
// =========================================================
// Host services come from the generated imports on a gadget's own
// build and from the native fakes while the `testing` feature is on,
// so the same paths work in both.
#[cfg(feature = "testing")]
use crate::testing::host as imports;
#[cfg(not(feature = "testing"))]
use crate::torchsnap::host as imports;

// The `catalog` import is in the gadget package, which the alias above
// does not cover.
#[cfg(feature = "testing")]
use crate::testing::host::catalog as catalog_import;
#[cfg(not(feature = "testing"))]
use crate::torchsnap::gadget::catalog as catalog_import;

pub use imports::logging as logging_host;
pub use imports::settings as settings_host;
pub use imports::website_metadata as website_metadata_host;
pub use imports::{assets, clipboard, filesystem, frecency, opener, path_resolver, platform};
pub use torchsnap::host::{command_types, http_types};

pub mod prelude {
    //! Common glob import for gadget authors.
    //!
    //! `use torchsnap_gadget_sdk::prelude::*;` pulls in the
    //! [`Gadget`] trait with [`GadgetEvent`], [`StartContext`],
    //! [`Cmd`] and the result and action types of the model crate
    //! (`ui`, [`SearchResponse`], [`Scored`], [`Slot`]), the
    //! `define_gadget!` macro that wires a gadget up, the SDK's
    //! helper modules (`cache`, `command`, `http`, `settings`,
    //! `sql_storage`, `time`, `website_metadata`, ...), the host
    //! import modules (`assets`, `clipboard`, `frecency`, `opener`,
    //! ...) and the logging macros.
    //!
    //! The older [`Search`], [`Messaging`], [`Lifecycle`] and
    //! [`TasksGuest`] traits, `define_legacy_gadget!` and the
    //! `impl_noop_*!` macros are in it too, for gadgets that are not
    //! yet a [`Gadget`]. The other generated guest traits and the
    //! `messaging` module's JSON helpers are imported from the crate
    //! root directly.
    pub use super::messaging::Messaging;
    pub use super::{
        Action, Actions, Cmd, Effect, EntryIcon, Icon, Never, RequestError, Scored, Search,
        SearchResponse, Slot, Sub, ViewRequest, ui,
    };
    pub use super::{Gadget, GadgetEvent, StartContext, StatsReply};
    pub use super::{Lifecycle, TasksGuest};
    #[allow(deprecated)]
    pub use super::{PostAction, ScoredEntry};
    pub use super::{
        assets, clipboard, filesystem, frecency, opener, path_resolver, platform,
        website_metadata_host,
    };
    pub use super::{cache, command, http, logging, settings, sql_storage, time, website_metadata};
    pub use super::{debug, error, info, trace, warn};
    // Macros re-exported through the prelude so a single
    // `use torchsnap_gadget_sdk::prelude::*;` is enough to
    // write a minimal gadget.
    pub use super::{define_gadget, define_legacy_gadget, impl_noop_messaging, impl_noop_tasks};
}

// =========================================================
// define_gadget!
//
// The component exports one guest trait per interface of the
// world. `wire_gadget!` implements them on a private unit struct
// by forwarding each call to `adapter`, which runs the `Gadget`
// the gadget wrote. The struct is the type `export!` registers,
// so the gadget's own type implements no generated trait itself.
// =========================================================

/// Register a gadget type as the WASM component implementation.
///
/// The type implements [`Gadget`]. Call this once, at the top of the
/// gadget's `lib.rs`, after the type and its impl. The macro answers
/// every export of the `gadget` world by running the gadget, so a
/// gadget writes no stub for what it does not use.
///
/// The argument is an identifier (a plain type name like
/// `MyGadget`).
#[macro_export]
macro_rules! define_gadget {
    ($gadget:ident) => {
        $crate::wire_gadget!(__TorchsnapGadgetWiring for $gadget);
        $crate::export!(__TorchsnapGadgetWiring);
    };
}

/// Implement every guest trait of the world on a new unit struct
/// `$wiring`, forwarding to the gadget `$gadget`. Separate from
/// `define_gadget!` so tests can build the wiring without registering
/// component exports.
#[doc(hidden)]
#[macro_export]
macro_rules! wire_gadget {
    ($wiring:ident for $gadget:ty) => {
        struct $wiring;

        impl $crate::LifecycleGuest for $wiring {
            fn enable() -> Result<(), String> {
                $crate::adapter::enable::<$gadget>()
            }

            fn disable() {
                $crate::adapter::disable::<$gadget>()
            }
        }

        impl $crate::GadgetEventsGuest for $wiring {
            fn describe() -> $crate::wit_gadget_events::GadgetInfo {
                $crate::adapter::describe::<$gadget>()
            }

            fn update(
                events: Vec<$crate::wit_gadget_events::GadgetEvent>,
            ) -> Result<$crate::wit_gadget_events::GadgetUpdate, String> {
                $crate::adapter::gadget_events_update::<$gadget>(events)
            }

            fn stats(item: String) -> Result<Vec<$crate::wit_gadget_events::StatRow>, String> {
                $crate::adapter::gadget_events_stats::<$gadget>(item)
            }
        }

        impl $crate::SettingEventsGuest for $wiring {
            fn on_setting_changed(key: String, value: String) {
                $crate::adapter::on_setting_changed::<$gadget>(key, value)
            }
        }

        impl $crate::ShortcutsGuest for $wiring {
            fn shortcut_pressed(id: String) -> Result<Vec<$crate::wit_ui_types::Effect>, String> {
                $crate::adapter::shortcut_pressed::<$gadget>(id)
            }
        }

        impl $crate::SearchGuest for $wiring {
            fn search(
                query: String,
                matched_prefix: Option<String>,
            ) -> $crate::wit_search::SearchResponse {
                $crate::adapter::search::<$gadget>(query, matched_prefix)
            }

            fn execute(command: String) -> Result<Vec<$crate::wit_ui_types::Effect>, String> {
                $crate::adapter::execute::<$gadget>(command)
            }
        }

        impl $crate::MessagingGuest for $wiring {
            fn handle_message(method: String, payload: String) -> Result<String, String> {
                $crate::adapter::handle_message::<$gadget>(method, payload)
            }
        }

        impl $crate::TasksGuest for $wiring {
            fn run_task(task_id: String) -> Result<(), String> {
                $crate::adapter::run_task::<$gadget>(task_id)
            }
        }
    };
}

/// Register a gadget written against the old traits (`Lifecycle`,
/// `Search`, `Messaging`). Interim: a later step removes the old traits
/// and this macro with them; write a `Gadget` and use `define_gadget!`.
#[macro_export]
macro_rules! define_legacy_gadget {
    ($gadget:ident) => {
        $crate::export!($gadget);
    };
}

// =========================================================
// Noop guest-export macros
//
// The `gadget` world exports `search`, `messaging` and `tasks`
// even when the gadget declares no RPC methods and
// no `[[tasks]]`. These macros fold the stub into a single
// line; misrouted calls still surface in host logs because
// the stub returns an error rather than silently succeeding.
// =========================================================

/// Stub `MessagingGuest` for gadgets that don't implement RPC.
///
/// Interim: a later step removes this with the old traits. A `Gadget` needs
/// no stub.
#[macro_export]
macro_rules! impl_noop_messaging {
    ($t:ty) => {
        impl $crate::MessagingGuest for $t {
            fn handle_message(method: String, _payload: String) -> Result<String, String> {
                Err(format!("gadget does not handle messages: {method}"))
            }
        }
    };
}

/// Stub `TasksGuest` for gadgets that declare no scheduled tasks.
///
/// Interim: a later step removes this with the old traits. A `Gadget` needs
/// no stub.
#[macro_export]
macro_rules! impl_noop_tasks {
    ($t:ty) => {
        impl $crate::TasksGuest for $t {
            fn run_task(task_id: String) -> Result<(), String> {
                Err(format!("gadget declares no scheduled tasks: {task_id}"))
            }
        }
    };
}
