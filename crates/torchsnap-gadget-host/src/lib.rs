// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget host: the central authority for the gadget lifecycle. It owns
//! all gadgets and is the single entry point for:
//!
//! - their registration and the settings they start with
//! - starting them in parallel, and restarting one that crashed
//! - turning them on and off by their `enabled.<id>` keys
//! - carrying a setting change to its gadget
//! - global shortcuts
//! - search, by catalog matching and by prefix
//! - running an action, and the sessions of their views
//! - disabling them all when the app quits
//!
//! [`GadgetHost`] is shared as `Arc<GadgetHost>` without a `Mutex`: its
//! fields are either immutable once it is set up or use interior
//! mutability (atomics, watch channels, locks of their own).

mod capabilities;
mod discovery;
mod effects;
mod entry_store;
mod gadget_host;
/// Loads the gadgets of the search roots into a [`GadgetHost`].
pub mod gadget_loader;
mod inline_pool;
mod lifecycle;
mod restart;
mod search_refresh;
pub mod settings_dispatch;
mod shortcuts;

pub use capabilities::{MIGRATION_TIMEOUT, ProvisioningContext};
pub use gadget_host::{GadgetHost, LoadFailure, Route};

#[cfg(test)]
mod error_texts;
#[cfg(test)]
mod page_error_texts;

#[cfg(test)]
pub(crate) mod tests;

// What the host asks of its services.
#[cfg(test)]
mod host_services_tests;
