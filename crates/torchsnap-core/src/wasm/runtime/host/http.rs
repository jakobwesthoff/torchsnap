// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// HTTP host import
//
// Thin bridge layer converting between WIT types and the
// native `HttpCap` capability. Permission checking and
// request execution happen inside `HttpCap`.
// =========================================================

use crate::caps::{HttpCapError, HttpMethod, HttpRequest, HttpResponse};
use crate::wasm::bindings;

// =========================================================
// From impls: WIT → Cap (inputs)
// =========================================================

impl From<bindings::torchsnap::host::http_types::HttpMethod> for HttpMethod {
    fn from(m: bindings::torchsnap::host::http_types::HttpMethod) -> Self {
        use bindings::torchsnap::host::http_types::HttpMethod as WitMethod;
        match m {
            WitMethod::Get => HttpMethod::Get,
            WitMethod::Post => HttpMethod::Post,
            WitMethod::Put => HttpMethod::Put,
            WitMethod::Patch => HttpMethod::Patch,
            WitMethod::Delete => HttpMethod::Delete,
            WitMethod::Head => HttpMethod::Head,
            WitMethod::Other(s) => HttpMethod::Other(s),
        }
    }
}

impl From<bindings::torchsnap::host::http_types::HttpRequest> for HttpRequest {
    fn from(r: bindings::torchsnap::host::http_types::HttpRequest) -> Self {
        HttpRequest {
            url: r.url,
            method: r.method.into(),
            headers: r.headers,
            body: r.body,
            timeout_ms: r.timeout_ms,
            max_body_size: r.max_body_size,
            insecure_tls: r.insecure_tls,
        }
    }
}

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<HttpResponse> for bindings::torchsnap::host::http_types::HttpResponse {
    fn from(r: HttpResponse) -> Self {
        Self {
            status: r.status,
            headers: r.headers,
            body: r.body,
        }
    }
}

impl From<HttpCapError> for bindings::torchsnap::host::http_types::HttpError {
    fn from(e: HttpCapError) -> Self {
        let message = e.guest_message();
        match e {
            HttpCapError::PermissionDenied(_) | HttpCapError::PrivateAddress(_) => {
                Self::PermissionDenied(message)
            }
            HttpCapError::ConnectionRefused(_) => Self::ConnectionRefused(message),
            HttpCapError::Timeout => Self::Timeout,
            HttpCapError::DnsFailed(_) => Self::DnsFailed(message),
            HttpCapError::TlsFailed(_) => Self::TlsFailed(message),
            HttpCapError::InvalidUrl(_) => Self::InvalidUrl(message),
            HttpCapError::InvalidMethod { .. } | HttpCapError::Other(_) => Self::Other(message),
        }
    }
}
