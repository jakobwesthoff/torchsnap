---
title: "Gate insecure_tls behind a manifest grant for HTTP gadget requests"
kind: bug
component: gadget-host
tags: [security, capabilities]
---
# Gate insecure_tls behind a manifest grant for HTTP gadget requests

Any gadget with any HTTP grant can turn off TLS certificate validation per request, because `insecure_tls` is not gated by the manifest. Found in a review of the HTTP capability (`HttpCap`, per-gadget); the review's date is not recorded in the original todo. The gadget author controls every request field, and the manifest grants only `origins`, so nothing stops the author from setting the flag.

## Problem
`insecure-tls: bool` is a plain per-request WIT field (`http-request`
in `gadgets/gadget-sdk/wit/deps/host/host.wit`, the `torchsnap:host`
package), passed through unchanged (`From<..::HttpRequest> for HttpRequest`
in `crates/torchsnap-core/src/wasm/runtime/host/http.rs`). It selects a
lazily built client (`HttpCap::insecure_client`, `build_insecure_client`
in `crates/torchsnap-core/src/caps/http.rs`) with
`danger_accept_invalid_certs(true)` (`HttpBuilder::build` in
`crates/torchsnap-core/src/network/http.rs`). No manifest field gates it,
since `HttpPermissionsDef`
(`crates/torchsnap-core/src/wasm/manifest/permissions/http.rs`) carries
only `origins`. The WIT comment on `http-request` frames the legitimate
use as local daemons with self-signed certs (Docker over TLS, k3s). That
is a loopback or private scenario, which matters for the fix. Checked on
R3's branch `rw-r3async` (2026-11-20), where requests start through
`requests.start-http` and still carry the flag.

## Impact
Medium. It silently removes a safety property the *user* assumes is on.
The real exposure is a gadget fetching from a user-trusted host with
validation off over a hostile network, exposing user data to interception
with no signal. Redirects and DNS answers can no longer lead such a
request to an internal endpoint: every redirect hop is checked against
`origins`, and a private destination is reached only through an origin
that names `localhost` or the IP literal (the same checks hold on the
insecure client).

## Suggested fix
Gate `insecure_tls` behind a dedicated manifest field such as
`allow_insecure_tls`. As defense in depth, restrict its effect to
non-public destinations, since disabling cert validation for public hosts
is essentially always wrong; private destinations are those an origin
names as `localhost` or an IP literal. Mirror the origins pattern: thread
the grant into `HttpPermissions` and `HttpCap`. If the grant is not
present, reject `insecure_tls` (`PermissionDenied`) rather than silently
honouring it.
