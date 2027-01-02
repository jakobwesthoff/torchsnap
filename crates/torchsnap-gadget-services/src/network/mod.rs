// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Network Infrastructure
//
// HTTP client abstraction that hides the underlying driver
// (reqwest) behind a small API. The `http` capability of a
// gadget sends its requests through it.
//
// The `website_metadata` submodule builds on the HTTP layer
// to provide a shared, cached website metadata service
// (title, description, favicon) for gadgets.
// =========================================================

mod destination;
mod http;
pub mod website_metadata;

pub use destination::{
    GuardedResolver, Lookup, PrivateAddressRefused, PrivateHost, is_private, private_host,
    system_lookup,
};
pub use http::RequestBuilder;
pub use http::{Http, HttpBuilder};
