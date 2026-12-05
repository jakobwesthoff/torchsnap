---
title: "HTTP error classification matches substrings of the request URL"
kind: bug
component: gadget-host
impact: low
tags: [error-handling, capabilities]
---
# HTTP error classification matches substrings of the request URL

The HTTP capability picks the `HttpError` variant a gadget receives by substring-matching the error text, which embeds the request URL, so a URL can steer the classification. Found in a review of the HTTP capability (`HttpCap`); the review's date is not recorded in the original todo.

## Problem
`HttpCapError::from_request_error` (`crates/torchsnap-caps/src/http.rs`, around line 125; unchanged on R3's branch `rw-r3async`, 2026-11-20, and at HEAD, 2026-12-05) does the right thing
first (a typed `re.is_timeout()`), then falls back to lowercasing the
entire error chain, which embeds the request URL, and substring-
matching `"tls"`, `"dns"`, `"ssl"`, `"handshake"`, `"certificate"`,
and similar. A URL like `https://tls.example.com/` can force an unrelated
failure into `TlsFailed` or `DnsFailed`. Since R3 the gadget reads the
error with `http.take`; the mapping to the WIT `http-error`
(`From<HttpCapError>` in `crates/torchsnap-gadget-runtime/src/runtime/host/http.rs`)
is the same.

A test for the fix: a TLS failure against a local server with a
self-signed certificate, requested as `https://127.0.0.1:<port>/dns`,
must come back as `TlsFailed`; today the `"dns"` check runs before the
TLS checks and reqwest's error text contains the URL, so it would come
back as `DnsFailed` (reasoned from the code, not run).

## Impact
Low and cosmetic. It only selects
which `HttpError` variant the guest receives, affects no allow or deny
decision or control flow, and discloses nothing the guest didn't
supply.

## Suggested fix
Replace substring matching over `Display` with
reqwest typed predicates. `is_timeout` is already used, and `is_connect`,
`is_redirect`, `is_body` or `is_decode`, `is_request` or `is_builder`, and `is_status` are available. Caveat: reqwest 0.13 (0.13.5 in `Cargo.lock`) exposes
no `is_dns()` or `is_tls()`, so `DnsFailed`, `ConnectionRefused`, and `TlsFailed`
cannot be reconstructed cleanly from predicates alone. If
that granularity is needed, walk `std::error::Error::source()` and
downcast to concrete types (`io::Error` kind, rustls error types)
rather than the URL-contaminated `Display` string. Otherwise, fold
the DNS and TLS ambiguity into a generic transport error. Stop matching over
strings that embed the URL. A redirect hop the grant refuses and a name
the guarded resolver refuses are already found by type
(`find_source::<Refusal>`, `find_source::<PrivateAddressRefused>`) before
the string match, and reach the guest as `permission-denied`; keep them
first when the rest changes.
