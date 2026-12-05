// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Network Infrastructure
//
// HTTP client abstraction that hides the underlying driver
// (reqwest) behind a simple, WASM-boundary-compatible API.
// Gadgets construct their own `Http` instance in `enable()`,
// similar to how `SqlStorage` is used for per-gadget databases.
//
// The `website_metadata` submodule builds on the HTTP layer
// to provide a shared, cached website metadata service
// (title, description, favicon) for gadgets.
// =========================================================

mod destination;
mod http;
pub mod website_metadata;

pub use destination::is_private;
pub(crate) use destination::{GuardedResolver, Lookup, PrivateAddressRefused, system_lookup};
pub use http::Http;
pub(crate) use http::RequestBuilder;
