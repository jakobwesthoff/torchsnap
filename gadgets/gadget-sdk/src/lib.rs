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
//! impl Gadget for MyGadget { /* start, query, update */ }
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
//! - `pub_export_macro: true`: emits `#[macro_export]` and a
//!   `pub use` re-export so downstream crates can reach the
//!   macro through `torchsnap_gadget_sdk::bindings::export!`.
//! - `default_bindings_module: "::torchsnap_gadget_sdk"`: sets
//!   the absolute path baked into the generated macro's
//!   recursive self-call. Without this, the recursive call
//!   resolves against the *caller's* crate root and fails to
//!   find the host bindings module.
//!
//! Both come from the same upstream concern: wit-bindgen's
//! default mode assumes the bindings and the `export!` live in
//! the same crate.

/// The generated bindings. Nothing in here is the API of the crate: the
/// SDK's own modules wrap it, and the macros reach it through this path.
#[doc(hidden)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "gadget",
        // The host services live in the dependency package `torchsnap:host`.
        generate_all,
        pub_export_macro: true,
        default_bindings_module: "::torchsnap_gadget_sdk::bindings",
    });
}

#[doc(hidden)]
pub use bindings::exports;
#[doc(hidden)]
pub use bindings::torchsnap;

// The macro that writes the author-facing mirrors of the host's errors; the
// modules below use it, so it is declared first.
#[macro_use]
mod wit_error;

#[doc(hidden)]
pub mod adapter;
pub mod app_commands;
pub mod assets;
pub mod blobs;
pub mod cache;
mod catalog;
pub mod clipboard;
pub mod clipboard_watch;
pub mod command;
pub mod dark_mode;
mod data;
mod effects;
mod executor;
pub mod filesystem;
pub mod frecency;
mod gadget;
pub mod http;
pub mod images;
pub mod jobs;
pub mod launchables;
pub mod logging;
pub mod opener;
pub mod path_resolver;
pub mod platform;
mod query;
pub mod runtime;
pub mod settings;
pub mod settings_page;
pub mod sql_storage;
pub mod system_actions;
pub mod time;
mod tree;
#[doc(hidden)]
pub mod views;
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
#[doc(hidden)]
pub use exports::torchsnap::gadget::gadget_events as wit_gadget_events;
#[doc(hidden)]
pub use exports::torchsnap::gadget::gadget_events::Guest as GadgetEventsGuest;
#[doc(hidden)]
pub use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
#[doc(hidden)]
pub use exports::torchsnap::gadget::query::Guest as QueryGuest;
#[doc(hidden)]
pub use exports::torchsnap::gadget::ui as wit_ui;
#[doc(hidden)]
pub use exports::torchsnap::gadget::ui::Guest as UiGuest;

// =========================================================
// Query types
//
// The result rows, the actions on them and what a gadget answers to
// a query or an action come from the model crate, which the host
// shares.
// =========================================================
pub use executor::{RequestError, StartError};
#[doc(hidden)]
pub use exports::torchsnap::gadget::query as wit_query;
pub use gadget::{Gadget, GadgetEvent, QueryRequest, StartContext, StatsRequest};
pub use query::MIN_KEYWORD_BYTES;
pub use settings_page::StatsReply;
#[doc(hidden)]
pub use torchsnap::gadget::catalog as wit_catalog;
#[doc(hidden)]
pub use torchsnap::gadget::tree as wit_tree;
#[doc(hidden)]
pub use torchsnap::gadget::ui_types as wit_ui_types;
pub use torchsnap_gadget_ui::{
    Cmd, Effect, Event, Never, OpenRequest, QueryResponse, Scored, Sub, Surface, View, ViewInfo,
    ViewRequest, limits, model, ui,
};
pub use torchsnap_ui_kit::{Action, Actions, Favicon, Icon, LaunchableIcon, Slot};
pub use views::{GadgetViews, ThenReply, ViewExt, notify, to_gadget};

// =========================================================
// Host imports
//
// Every host service has an SDK module of its own with the types it shows
// (`app_commands`, `assets`, `blobs`, `clipboard`, `clipboard_watch`, `command`, `dark_mode`,
// `filesystem`, `frecency`, `http`, `images`, `launchables`, `logging`, `opener`,
// `path_resolver`, `platform`, `settings`, `sql_storage`, `system_actions`, `time`,
// `website_metadata`). The modules call the generated imports through the
// alias below, and no generated item is public API.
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
#[cfg(feature = "testing")]
use crate::testing::host::ui_host as ui_host_import;
#[cfg(not(feature = "testing"))]
use crate::torchsnap::gadget::catalog as catalog_import;
#[cfg(not(feature = "testing"))]
use crate::torchsnap::gadget::ui_host as ui_host_import;

pub mod prelude {
    //! Common glob import for gadget authors.
    //!
    //! `use torchsnap_gadget_sdk::prelude::*;` pulls in the
    //! [`Gadget`] trait with [`GadgetEvent`], [`StartContext`],
    //! [`Cmd`] and the result and action types of the model crate
    //! (`ui`, [`QueryResponse`], [`Scored`], [`Slot`]), the
    //! `define_gadget!` macro that wires a gadget up, the SDK's
    //! modules of the host services (`app_commands`, `assets`, `blobs`, `cache`,
    //! `clipboard`, `clipboard_watch`, `command`, `dark_mode`, `filesystem`, `frecency`, `http`,
    //! `images`, `launchables`, `logging`, `opener`, `path_resolver`, `platform`,
    //! `settings`, `sql_storage`, `system_actions`, `time`, `website_metadata`) and the
    //! logging macros.
    pub use super::website_metadata;
    pub use super::{
        Action, Actions, Cmd, Effect, Event, Favicon, Icon, LaunchableIcon, Never, OpenRequest,
        QueryResponse, RequestError, Scored, Slot, StartError, Sub, Surface, View, ViewRequest, ui,
    };
    pub use super::{
        Gadget, GadgetEvent, MIN_KEYWORD_BYTES, QueryRequest, StartContext, StatsReply,
        StatsRequest, ThenReply, ViewExt, notify, to_gadget,
    };
    pub use super::{
        app_commands, assets, blobs, clipboard, clipboard_watch, filesystem, frecency, opener,
        path_resolver, platform,
    };
    pub use super::{cache, command, http, images, logging, settings, sql_storage, time};
    pub use super::{dark_mode, launchables, system_actions};
    pub use super::{debug, error, info, trace, warn};
    // Macros re-exported through the prelude so a single
    // `use torchsnap_gadget_sdk::prelude::*;` is enough to
    // write a minimal gadget.
    pub use super::define_gadget;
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
///
/// A gadget with views lists them: `define_gadget!(Calculator, views:
/// [CalcView, EntryView])`. Each view's `Context` is the gadget type.
///
/// ```compile_fail
/// // A view runs with its gadget's value as its context, so a view whose
/// // `Context` is another type does not belong to this gadget.
/// use torchsnap_gadget_sdk::prelude::*;
///
/// struct Calculator;
/// struct Other;
///
/// impl Gadget for Calculator {
///     type Msg = String;
///     fn start(_ctx: StartContext) -> Result<(Self, Cmd<String>), String> {
///         Ok((Calculator, Cmd::none()))
///     }
/// }
///
/// struct CalcView;
///
/// impl View for CalcView {
///     const NAME: &'static str = "calc";
///     type Context = Other;
///     type Msg = String;
///     fn open(_: &Other, _: OpenRequest) -> Result<(Self, Cmd<String>), String> {
///         Ok((CalcView, Cmd::none()))
///     }
///     fn update(&mut self, _: &Other, _: Event<String>) -> Cmd<String> {
///         Cmd::none()
///     }
///     fn view(&self) -> ui::Primitive<String> {
///         ui::status_line(ui::Line::sanitized("calc"))
///     }
/// }
///
/// torchsnap_gadget_sdk::wire_gadget!(Wiring for Calculator, views: [CalcView]);
/// ```
#[macro_export]
macro_rules! define_gadget {
    ($gadget:ident) => {
        $crate::wire_gadget!(__TorchsnapGadgetWiring for $gadget);
        $crate::bindings::export!(__TorchsnapGadgetWiring);
    };
    ($gadget:ident, views: [$($view:ty),* $(,)?]) => {
        $crate::wire_gadget!(__TorchsnapGadgetWiring for $gadget, views: [$($view),*]);
        $crate::bindings::export!(__TorchsnapGadgetWiring);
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
        $crate::wire_gadget!(@gadget $wiring for $gadget);

        // A gadget without views describes none and opens none; the host
        // never opens a view `ui.describe` did not name.
        impl $crate::UiGuest for $wiring {
            fn describe() -> Vec<$crate::wit_ui_types::ViewInfo> {
                Vec::new()
            }

            fn open(
                _session: u64,
                _request: $crate::wit_ui_types::OpenRequest,
            ) -> Result<$crate::wit_ui_types::ViewUpdate, String> {
                Err("the gadget has no views".to_owned())
            }

            fn update(
                _session: u64,
                _events: Vec<$crate::wit_ui_types::Event>,
                _state: $crate::wit_ui_types::HostState,
            ) -> Result<$crate::wit_ui_types::ViewUpdate, String> {
                Err("the gadget has no views".to_owned())
            }

            fn close(_session: u64) {}
        }

        impl $crate::GadgetViews for $gadget {
            fn views() -> Vec<$crate::ViewInfo> {
                Vec::new()
            }
        }
    };
    ($wiring:ident for $gadget:ty, views: [$($view:ty),* $(,)?]) => {
        $crate::wire_gadget!(@gadget $wiring for $gadget);

        // Each call reaches the view it names: `open` by the request's
        // view, `update` and `close` by the view the session shows.
        impl $crate::UiGuest for $wiring {
            fn describe() -> Vec<$crate::wit_ui_types::ViewInfo> {
                $crate::views::describe::<$gadget>()
            }

            fn open(
                session: u64,
                request: $crate::wit_ui_types::OpenRequest,
            ) -> Result<$crate::wit_ui_types::ViewUpdate, String> {
                $(
                    if request.view == <$view as $crate::View>::NAME {
                        return $crate::views::open_export::<$gadget, $view>(session, request);
                    }
                )*
                Err(format!("the gadget has no view {:?}", request.view))
            }

            fn update(
                session: u64,
                events: Vec<$crate::wit_ui_types::Event>,
                state: $crate::wit_ui_types::HostState,
            ) -> Result<$crate::wit_ui_types::ViewUpdate, String> {
                let view = $crate::views::session_view(session)
                    .ok_or_else(|| format!("no session {session} is open"))?;
                $(
                    if view == <$view as $crate::View>::NAME {
                        return $crate::views::update_export::<$gadget, $view>(session, events, state);
                    }
                )*
                Err(format!("the gadget has no view {view:?}"))
            }

            fn close(session: u64) {
                let Some(view) = $crate::views::session_view(session) else {
                    return;
                };
                $(
                    if view == <$view as $crate::View>::NAME {
                        $crate::views::close_export::<$gadget, $view>(session);
                    }
                )*
            }
        }

        impl $crate::GadgetViews for $gadget {
            fn views() -> Vec<$crate::ViewInfo> {
                vec![$($crate::ViewInfo::of::<$view>()),*]
            }
        }
    };
    (@gadget $wiring:ident for $gadget:ty) => {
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
            fn update(
                request: $crate::wit_gadget_events::UpdateRequest,
            ) -> Result<$crate::wit_gadget_events::GadgetUpdate, String> {
                $crate::adapter::gadget_events_update::<$gadget>(request)
            }

            fn stats(
                request: $crate::wit_gadget_events::StatsRequest,
            ) -> Result<$crate::wit_tree::Tree, String> {
                $crate::adapter::gadget_events_stats::<$gadget>(request)
            }
        }

        impl $crate::QueryGuest for $wiring {
            fn describe() -> $crate::wit_query::QueryInfo {
                $crate::adapter::describe::<$gadget>()
            }

            fn answer(request: $crate::wit_query::QueryRequest) -> $crate::wit_query::QueryResponse {
                $crate::adapter::query::<$gadget>(request)
            }
        }
    };
}

#[cfg(test)]
mod surface_tests;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod prelude_tests;
