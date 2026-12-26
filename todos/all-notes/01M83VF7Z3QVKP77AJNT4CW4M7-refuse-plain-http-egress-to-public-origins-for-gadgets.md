---
title: "Refuse plain http egress to public origins for gadgets"
kind: feature
component: gadget-host
horizon: someday
origin: idea
tags: [gpui-rewrite, security, capabilities]
---
# Refuse plain http egress to public origins for gadgets

Idea from the netredir work (2026-11-21, a redirect todo that was deleted when its work landed), approved for filing by Jakob on 2026-11-23. A gadget that lists an `http://` origin in `[permissions.http]` sends its requests, and whatever the user's data they carry, unencrypted over the internet. The host could refuse a plain `http://` origin whenever the destination is not local.

## Goal

The HTTP grant refuses an `http://` URL unless the host is `localhost`, a loopback or private address, or a name the grant lists in `local-network` (such as `nas.local`, which resolves privately), at the same places the grant already decides: the request URL and every redirect hop (`crates/torchsnap-gadget-services/src/caps/http.rs`, the origin check and the redirect check, which already treat private destinations and the `localhost` entry). The install review flags an `http://` origin that the rule would refuse, and the manifest rules (`gadgets/gadget-manifest`) could refuse it at parse time so the SDK harness fails the author's test, too.

## Open questions

- Whether any gadget has a real need for plain http to a public host (a device on the LAN is private and stays allowed; a public IoT endpoint or a test server is not).
- Whether the refusal is a manifest rule, a runtime refusal as `http-error.denied` (`start-error.denied` at the first hop), or both. A runtime refusal needs the doc sentence of that error in `host.wit` and in the author docs.
- How an upgrade-to-https redirect (an `http://` URL answered with a redirect to `https://`) is treated: the first hop is the plain one.

## Revisit when

A gadget or a user asks for http to a public host, or when the HTTP grant is next reworked.

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
