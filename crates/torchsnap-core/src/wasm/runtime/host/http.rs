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

use super::super::GadgetState;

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
            HttpCapError::PermissionDenied(_) => Self::PermissionDenied(message),
            HttpCapError::ConnectionRefused(_) => Self::ConnectionRefused(message),
            HttpCapError::Timeout => Self::Timeout,
            HttpCapError::DnsFailed(_) => Self::DnsFailed(message),
            HttpCapError::TlsFailed(_) => Self::TlsFailed(message),
            HttpCapError::InvalidUrl(_) => Self::InvalidUrl(message),
            HttpCapError::InvalidMethod { .. } | HttpCapError::Other(_) => Self::Other(message),
        }
    }
}

// =========================================================
// Host trait impl
// =========================================================

/// The timeout the host's client applies to a request that names none.
const DEFAULT_REQUEST_TIMEOUT_MS: u32 = 30_000;

impl bindings::torchsnap::host::http::Host for GadgetState {
    fn fetch(
        &mut self,
        request: bindings::torchsnap::host::http_types::HttpRequest,
    ) -> Result<
        bindings::torchsnap::host::http_types::HttpResponse,
        bindings::torchsnap::host::http_types::HttpError,
    > {
        let mut native_request: HttpRequest = request.into();
        native_request.timeout_ms =
            self.timeout_within_ceiling(native_request.timeout_ms, DEFAULT_REQUEST_TIMEOUT_MS);
        let wait = self.budget.host_wait();
        let fetched = self.caps().http().fetch(native_request);
        drop(wait);
        let response = self
            .logged("gadget.cap.http", "fetch", fetched)
            .map_err(bindings::torchsnap::host::http_types::HttpError::from)?;
        Ok(response.into())
    }
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::host::http::Host;
    use bindings::torchsnap::host::http_types::{
        HttpError as Wit, HttpMethod as WitMethod, HttpRequest as WitRequest,
    };

    use super::super::test_support::{OP, edit_caps, failures, state_with_console};
    use super::*;
    use crate::caps::HttpCap;
    use crate::console::Collector;

    fn get(url: &str) -> WitRequest {
        WitRequest {
            url: url.to_owned(),
            method: WitMethod::Get,
            headers: Vec::new(),
            body: None,
            timeout_ms: None,
            max_body_size: None,
            insecure_tls: false,
        }
    }

    /// A state that may reach `https://a.test` only. The wildcard origin
    /// would let a request through to the network.
    fn state_allowing_one_origin(collector: &Collector) -> GadgetState {
        let mut state = state_with_console(collector);
        edit_caps(&mut state, |caps| {
            caps.http = Some(std::sync::Arc::new(HttpCap::new(vec![
                "https://a.test".to_owned(),
            ])));
        });
        state
    }

    /// The default the host clamps against is the client's own.
    #[test]
    fn the_default_request_timeout_is_the_clients() {
        assert_eq!(
            u64::from(DEFAULT_REQUEST_TIMEOUT_MS),
            crate::network::DEFAULT_TIMEOUT.as_millis() as u64
        );
    }

    /// A guest that asks to wait for 49 days on a server that answers after
    /// three seconds is cut at the ceiling of its call.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_may_not_wait_past_the_ceiling_of_its_call() {
        use httpmock::prelude::*;

        let server = MockServer::start();
        let _slow = server.mock(|when, then| {
            when.method(GET).path("/slow");
            then.status(200).delay(std::time::Duration::from_secs(3));
        });
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);
        edit_caps(&mut state, |caps| {
            caps.http = Some(std::sync::Arc::new(HttpCap::with_client(
                vec!["*".to_owned()],
                std::sync::Arc::new(crate::network::Http::new()),
            )));
        });
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_millis(100),
            std::time::Duration::from_millis(400),
        );
        let mut request = get(&server.url("/slow"));
        request.timeout_ms = Some(u32::MAX);
        let started = std::time::Instant::now();

        let error = state.fetch(request).expect_err("the wait is cut");

        assert!(matches!(error, Wit::Timeout), "{error:?}");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(2_500),
            "waited {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn an_origin_off_the_list_reaches_the_gadget_as_before_and_is_recorded() {
        let collector = Collector::new(true);
        let mut state = state_allowing_one_origin(&collector);

        let error = state
            .fetch(get("https://b.test/x"))
            .expect_err("the origin is not allowed");

        assert!(
            matches!(&error, Wit::PermissionDenied(origin) if origin == "https://b.test"),
            "{error:?}"
        );
        let records = failures(&collector, "gadget.cap.http");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].message,
            "fetch failed: origin not permitted: https://b.test"
        );
        assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
        assert_eq!(records[0].op, Some(OP));
    }

    #[test]
    fn a_url_that_does_not_parse_records_the_parse_error_the_gadget_gets_in_its_own_words() {
        let collector = Collector::new(true);
        let mut state = state_allowing_one_origin(&collector);

        let error = state
            .fetch(get("not a url"))
            .expect_err("the URL does not parse");

        assert!(
            matches!(
                &error,
                Wit::InvalidUrl(message)
                    if message == "could not parse URL: relative URL without a base"
            ),
            "{error:?}"
        );
        let records = failures(&collector, "gadget.cap.http");
        assert_eq!(
            records[0].message,
            "fetch failed: invalid url: relative URL without a base"
        );
    }

    /// A request waits in the host, which is not guest compute: the wait
    /// comes off the guest time the call has used.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_is_credited_as_waiting() {
        use httpmock::prelude::*;

        let server = MockServer::start();
        let _slow = server.mock(|when, then| {
            when.method(GET).path("/slow");
            then.status(200)
                .delay(std::time::Duration::from_millis(300));
        });
        let collector = Collector::new(true);
        let mut state = state_with_console(&collector);
        edit_caps(&mut state, |caps| {
            caps.http = Some(std::sync::Arc::new(HttpCap::with_client(
                vec!["*".to_owned()],
                std::sync::Arc::new(crate::network::Http::new()),
            )));
        });
        state.budget.start(
            std::time::Instant::now(),
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(5),
        );

        state.fetch(get(&server.url("/slow"))).expect("the answer");

        let left = state
            .budget
            .guest_time_left(std::time::Instant::now())
            .expect("a call runs");
        assert!(
            left > std::time::Duration::from_millis(900),
            "{left:?} of 1 s are left: the 300 ms wait was charged as guest time"
        );
    }
}
