// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTTP requests from a gadget.
//!
//! [`fetch_async`] starts the request on the host and waits for its
//! outcome inside a task (`Cmd::task`, `Cmd::run`). The host checks the
//! manifest's `[permissions.http]` origins when the request starts, so a
//! refused origin is a [`RequestError::Rejected`].

pub use crate::http_types::{HttpError, HttpRequest, HttpResponse};

use crate::executor::{RequestError, awaited, settled};
use crate::imports::requests;

/// Send `request` and wait for the response. The wait ends when the host
/// delivers the response, and dropping the future first cancels the
/// request.
pub async fn fetch_async(request: HttpRequest) -> Result<HttpResponse, RequestError<HttpError>> {
    let started = requests::start_http(&request);
    settled(awaited::<Result<HttpResponse, HttpError>>(started).await)
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HttpError {}
