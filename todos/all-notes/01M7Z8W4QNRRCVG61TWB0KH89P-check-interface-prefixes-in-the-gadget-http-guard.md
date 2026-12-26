---
title: "Check interface prefixes in the gadget HTTP guard"
kind: improvement
component: gadget-host
horizon: someday
origin: review
tags: [security, capabilities]
---
# Check interface prefixes in the gadget HTTP guard

The gadget HTTP guard decides by address range which destinations count as private (`is_private` in `crates/torchsnap-gadget-services/src/network/destination.rs`). On an IPv6 network a device's global address counts as public: another LAN device, the router (for example `::1` of the /64) and the Mac itself (a service bound to `::`). So the promise that a gadget without a local-network grant cannot reach the local network does not hold on a dual-stack network. Found by the netredir diff review (finding N1, 2026-11-21).

Today this is a documented limitation only (the released CHANGELOG entry of the guard and https://docs.torchsnap.app/development/manifest/#private-addresses). Jakob asked for this todo on 2026-11-21 and doubts that it will ever be built rather than stay documented.

## Goal

Treat an address as private when it lies in an on-link prefix of one of the Mac's interfaces, and when it is one of the Mac's own addresses.

## Proposal

- Read the interface addresses and their prefixes with `getifaddrs`.
- Apply the check to both kinds of destination: the addresses a resolver returns for a hostname, and IP literals in a URL or a redirect.

## Done when

- A global IPv6 address of a LAN device, the router and the Mac itself is refused like a private address, for resolver results and for literals, with tests for each.
- The limitation on the docs site's manifest page is removed or narrowed to what remains, and a new CHANGELOG entry says so. The released entry stays as it is.

## Revisit when

No trigger known; reconsider at the next sweep.
