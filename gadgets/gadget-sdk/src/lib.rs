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
//! - `pub_export_macro: true` — emits `#[macro_export]` and a
//!   `pub use` re-export so downstream crates can reach the
//!   macro through `torchsnap_gadget_sdk::bindings::export!`.
//! - `default_bindings_module: "::torchsnap_gadget_sdk"` — sets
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

/// `GadgetViews` without views, for the gadgets the SDK's own tests start
/// without a wiring.
#[cfg(test)]
macro_rules! without_views {
    ($($gadget:ty),* $(,)?) => {
        $(
            impl $crate::GadgetViews for $gadget {
                fn views() -> Vec<$crate::ViewInfo> {
                    Vec::new()
                }
            }
        )*
    };
}

#[doc(hidden)]
pub mod adapter;
pub mod assets;
pub mod cache;
mod catalog;
pub mod clipboard;
pub mod command;
mod data;
mod effects;
mod executor;
pub mod filesystem;
pub mod frecency;
mod gadget;
pub mod http;
pub mod logging;
pub mod opener;
pub mod path_resolver;
pub mod platform;
mod query;
pub mod runtime;
pub mod settings;
pub mod settings_page;
pub mod sql_storage;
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
// Search types
//
// The result rows, the actions on them and what a gadget answers to
// a search or an action come from the model crate, which the host
// shares.
// =========================================================
pub use executor::{RequestError, StartError};
#[doc(hidden)]
pub use exports::torchsnap::gadget::query as wit_query;
pub use gadget::{CatalogOutcome, Gadget, GadgetEvent, QueryRequest, StartContext, StatsRequest};
pub use settings_page::StatsReply;
#[doc(hidden)]
pub use torchsnap::gadget::catalog as wit_catalog;
#[doc(hidden)]
pub use torchsnap::gadget::tree as wit_tree;
#[doc(hidden)]
pub use torchsnap::gadget::ui_types as wit_ui_types;
pub use torchsnap_gadget_ui::{
    Action, Actions, Cmd, Effect, Event, Icon, Never, OpenRequest, QueryResponse, Scored, Slot,
    Sub, View, ViewInfo, ViewRequest, limits, model, ui,
};
pub use views::{GadgetViews, ThenReply, ViewExt, notify, to_gadget};

// =========================================================
// Host import re-exports
//
// The generated import modules live deep under
// `torchsnap::gadget::<iface>`; flat aliases shorten gadget
// call sites and keep the SDK as the single point of contact
// between gadget code and the WIT boundary.
//
// Only the services without an SDK module of their own are public under
// the name of their WIT interface; `logging`, `settings`, `http`,
// `command`, `website_metadata` and `sql_storage` are SDK modules that
// wrap theirs.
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
    //! helper modules (`cache`, `command`, `http`, `settings`,
    //! `sql_storage`, `time`, `website_metadata`, ...), the host
    //! import modules (`assets`, `clipboard`, `frecency`, `opener`,
    //! ...) and the logging macros.
    pub use super::{
        Action, Actions, Cmd, Effect, Event, Icon, Never, OpenRequest, QueryResponse, RequestError,
        Scored, Slot, StartError, Sub, View, ViewRequest, ui,
    };
    pub use super::{
        CatalogOutcome, Gadget, GadgetEvent, QueryRequest, StartContext, StatsReply, StatsRequest,
        ThenReply, ViewExt, notify, to_gadget,
    };
    pub use super::{assets, clipboard, filesystem, frecency, opener, path_resolver, platform};
    pub use super::{cache, command, http, logging, settings, sql_storage, time, website_metadata};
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
///     fn view(&self) -> ui::Node<String> {
///         ui::text("calc").into()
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
        // never opens a view `describe` did not name.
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

            fn close(_session: u64, _info: $crate::wit_ui_types::CloseInfo) {}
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

            fn close(session: u64, _info: $crate::wit_ui_types::CloseInfo) {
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
mod prelude_tests {
    /// The `pub use` and `pub mod` statements of `source` that are not
    /// marked `#[doc(hidden)]`, each as one string.
    fn public_statements(source: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut hidden = false;
        let mut lines = source.lines();
        while let Some(line) = lines.next() {
            let line = line.trim();
            if line.starts_with("#[doc(hidden)]") {
                hidden = true;
                continue;
            }
            if line.starts_with("#[") || line.starts_with("//") || line.is_empty() {
                continue;
            }
            if line.starts_with("pub use ") || line.starts_with("pub mod ") {
                let mut statement = line.to_owned();
                while !statement.ends_with(';') && !statement.ends_with('{') {
                    let Some(next) = lines.next() else { break };
                    statement.push(' ');
                    statement.push_str(next.trim());
                }
                if !hidden {
                    found.push(statement);
                }
            }
            hidden = false;
        }
        found
    }

    /// What marks a path into the generated bindings or the module the
    /// `testing` feature swaps for them.
    const RAW: [&str; 4] = ["imports::", "torchsnap::", "exports::", "wit_"];

    /// Neither the crate root nor the prelude names a generated or raw
    /// item that is not `#[doc(hidden)]`, so a gadget's imports do not move
    /// with the WIT.
    #[test]
    fn no_public_item_of_the_root_or_the_prelude_is_generated_or_raw() {
        let source = include_str!("lib.rs");
        let end = source
            .find("#[cfg(test)]\nmod prelude_tests")
            .expect("the tests follow");
        let raw: Vec<String> = public_statements(&source[..end])
            .into_iter()
            .filter(|statement| RAW.iter().any(|marker| statement.contains(marker)))
            .collect();
        assert!(raw.is_empty(), "generated or raw public items: {raw:#?}");
    }

    /// The generated bindings live in a module that is `#[doc(hidden)]`, and
    /// the paths the SDK uses to reach them are hidden re-exports of it, so
    /// the documentation of the crate shows no generated item.
    #[test]
    fn the_generated_bindings_are_in_a_hidden_module() {
        let source = include_str!("lib.rs");
        let generate = source
            .find("wit_bindgen::generate!({")
            .expect("the bindings are generated here");
        let module = source[..generate]
            .rfind("#[doc(hidden)]\npub mod bindings {")
            .expect("the invocation is inside a hidden `bindings` module");
        assert!(
            source[module..generate].matches('{').count() == 1,
            "nothing but the module opens before the invocation"
        );
        assert!(source.contains("default_bindings_module: \"::torchsnap_gadget_sdk::bindings\""));
        for hidden in ["pub use bindings::exports;", "pub use bindings::torchsnap;"] {
            let at = source
                .find(hidden)
                .unwrap_or_else(|| panic!("`{hidden}` is there"));
            assert!(
                source[..at].trim_end().ends_with("#[doc(hidden)]"),
                "`{hidden}` is hidden"
            );
        }
    }

    /// The modules that wrap a host service own the types they show: none
    /// re-exports a generated or raw item.
    #[test]
    fn a_wrapper_module_re_exports_no_generated_or_raw_item() {
        let modules = [
            ("assets", include_str!("assets.rs")),
            ("clipboard", include_str!("clipboard.rs")),
            ("filesystem", include_str!("filesystem.rs")),
            ("frecency", include_str!("frecency.rs")),
            ("opener", include_str!("opener.rs")),
            ("path_resolver", include_str!("path_resolver.rs")),
            ("platform", include_str!("platform.rs")),
        ];
        for (name, source) in modules {
            let end = source.find("#[cfg(test)]").unwrap_or(source.len());
            for statement in public_statements(&source[..end]) {
                let raw = RAW.iter().any(|marker| statement.contains(marker))
                    || statement.contains("crate::imports");
                assert!(!raw, "`{name}` re-exports `{statement}`");
            }
        }
    }
}
