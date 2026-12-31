# 20. Gate opener and HTTP calls by manifest allowlists and leave a gadget's own assets ungated

Date: 2026-04-19

## Status

Accepted

Amended by [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md): `http` has a `start` and a `take` call with records of its own, and a relative path is an `invalid-path`.

Amended by [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md): a gadget that imports `opener` or `http` without its permission is refused at load.

Amended by [112. Name each URL scheme a gadget opens and refuse the file scheme](0112-name-each-url-scheme-a-gadget-opens-and-refuse-the-file-scheme.md): a gadget names every URL scheme it opens, as `"*"` and `file` are refused.

## Context

A gadget runs in a sandbox whose reach is its host imports (ADR 19). Opening
a URL or a path in the operating system's registered application and calling
HTTP origins reach outside the gadget, so a gadget must not get them
unasked. A gadget also needs to read the data files it ships inside its own
archive without declaring each of them.

An unrestricted `open-url` lets any installed gadget open `file://`,
`javascript:` or deep-link URLs that trigger actions in other applications. A
per-URL allowlist for HTTP is more granular but impractical for gadgets that
query parameterized URLs.

## Decision

**Two permission models.** A resource that lies outside the gadget is gated by
an explicit allowlist in the manifest, and the call is denied unless the
manifest grants it. A resource that is shipped inside the gadget's own archive
is trusted by where it lies, and its import is not gated. A new capability
names which model applies.

**Opener, an allowlist.** The WIT interface `opener` has `open-url`,
`open-path` and `reveal-path`. A gadget declares what it may do under
`[permissions.opener]`: the URL `schemes` it may open (`["https", "http"]`),
and the booleans `open-path` and `reveal-path`. The host enforces them on
every call. A scheme the section does not list, or a path operation it does not
grant, returns `denied`. A gadget that imports `opener` without the section is
refused at load. The booleans do not constrain which paths a gadget may
target: a path-root allowlist would not narrow the threat of a malicious
author, since the payload can ship inside the archive itself, and the
legitimate uses need broad access. The trust signal is the manifest
declaration, which the install review shows.

**HTTP, an origin allowlist.** The WIT interface `http` starts a request
(`start`) and reads its outcome (`take`), with the requests running on the
host (ADR 44). A gadget declares the origins it may reach under
`[permissions.http]` with `origins`, such as `["https://api.duckduckgo.com"]`.
The origin `"*"` opts the gadget into trust-all mode, which the review shows.
A gadget that imports `http` without that grant is refused at load. The
manifest parser normalizes every declared origin with
`Url::origin().ascii_serialization()`, so `https://API.EXAMPLE.COM` and
`https://api.example.com:443` compare equal to the origin of a request, and an
invalid origin fails the gadget's load. `http-request` has the method, the
headers, an optional body, an optional `timeout-ms`, an optional
`max-body-bytes` and `insecure-tls`. Both optional limits default to host
values. `http-error` separates a denied origin, a refused connection, a
timeout, a DNS failure, a TLS failure and anything else. There is no catch-all
beyond `other`.

**Assets, no gate.** The interface `assets` has `read(path)` and
`exists(path)` on the gadget's own archive and takes no manifest section. The
path goes through the same path guard as the manifest's paths (ADR 19), which
is the one security boundary: it rejects an invalid path as `invalid-path`, a
missing file is `not-found` and any other failure is `io`. `read` returns the
whole file in one call, with no handle, no partial read and no seek.

## Consequences

- A reviewer or a user can audit what a gadget opens and which origins it
  reaches from the manifest alone, and the install review shows both (ADR 18).
- A gadget without `[permissions.opener]` or `[permissions.http]` cannot
  import the interface.
- The path guard now protects the asset reads as well, so a regression in it
  would reach every capability that goes through the gadget's source.
