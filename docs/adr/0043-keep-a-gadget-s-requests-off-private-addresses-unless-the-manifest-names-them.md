# 43. Keep a gadget's requests off private addresses unless the manifest names them

Date: 2026-12-05

## Status

Accepted

## Context

A gadget sends web requests through the host, the part of Torchsnap that
runs the gadgets. Its manifest lists the origins it may reach, such as
`https://api.example.com`, or `"*"` for any (ADR 42).

Some addresses do not lead to the internet. They lead to the user's own
computer, such as `localhost`, or to a device on the local network, such as
a router or a NAS. This text calls them private addresses. Some gadgets need
them: one that controls a service on the computer talks to it at an address
such as `http://localhost:9993`.

The list of origins alone does not show whether a gadget reaches such an
address. `"*"` covers them without naming one. The name of a public-looking
origin can resolve to a private address, as whoever controls its DNS decides
where it leads. And a server on the internet can answer with a redirect to
one.

## Decision

A request of a gadget reaches a private address only when the manifest names
it. This also holds under `"*"`. There are two ways to name one:

- An entry in `origins` with `localhost` or an IP address, such as
  `http://localhost:9993`. It grants exactly this scheme, address and port.
- An entry in `local-network`, for a service that is found by its name, such
  as `http://nas.lan:8123`. Only then may the name resolve to a private
  address. The entry must be in `origins` too, and `"*"` is not accepted
  here.

The install review marks both as a warning and says "on your local network",
or for the computer itself "on this Mac" or "on this computer". For a name,
whoever controls its DNS can point it at any device on the local network.
The user accepts that with the install.

**Names.** The host checks the addresses that a name resolves to and
connects only to those that passed. So the check holds for the address that
the request really goes to, even when the name resolves differently from one
time to the next.

**Redirects.** A redirect leads to a private address only when the manifest
names that address and the redirect comes from a private address itself. So
a server on the internet can't steer a request into a service on the local
network.

## Consequences

- A gadget that lists an origin such as `http://nas.lan:8123` only in
  `origins` is refused when the name resolves to a private address. Its
  author has to add it to `local-network`.
- `is_private` in
  `crates/torchsnap-gadget-services/src/network/destination.rs` decides
  which addresses are private. It goes by address ranges. On an IPv6
  network, devices also have global addresses, which count as public. So a
  device on the local network stays reachable that way.
- Some VPN tools answer every name with an address of their own and resolve
  the real one themselves. Under them the check does not hold for names.
