---
title: "Gate insecure_tls behind a manifest grant for HTTP gadget requests"
kind: bug
status: needs-discussion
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
(`gadgets/gadget-manifest/src/permissions/http.rs`) carries
only `origins`. The WIT comment on `http-request` frames the legitimate
use as local daemons with self-signed certs (Docker over TLS, k3s). That
is a loopback or private scenario, which matters for the fix. Checked on
R3's branch `rw-r3async` (2026-11-20), where requests start through
`requests.start-http`. In 0.11.0 they start through `http.start` and still carry the flag.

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

## Decisions

- 2026-11-23, Jakob (asqr 01M83W43D8T2DGJRKXZPQ3MKFG, whole-API review P5): the proposal to drop the per-request field and list the origins whose certificate the host does not check in the manifest (`[permissions.http] insecure-tls = ["https://localhost:2376"]`, only `localhost` or IP literals, each also in `origins`, shown as a warning in the install review) is not taken now. Verbatim: "wir sind ja noch nicht bei 1.0 sondern nur auf dem weg dahin, wir lassen es erstmal so und entscheiden dann vor 1.0 nochmal". The field stays for U7's 0.11.0; this todo must be decided before the 1.0 declaration, because a gate added after 1.0 would refuse 1.0 gadgets that set the flag.

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
